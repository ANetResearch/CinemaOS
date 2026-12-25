//! Evaluation over HTTP: the held-out prompts are answered by an inference server with the OpenAI
//! chat API, many at a time, instead of by `cinema-model/training/generate.py` on cards of ours.
//!
//! The server holds the base model and answers for an adapter when a request names it as its
//! `model`. Adapters it does not list are handed to it with `POST /v1/load_lora_adapter`
//! (`lora_name`, `lora_path`) and taken back at the end; both routes are those of vLLM, and the
//! adapter directory must be readable by the server under the same path.
//!
//! The predictions have the form `generate.py` writes, so scoring does not know the difference.
//! `seconds` is a request's share of the time: its duration over the number of requests at once.

use crate::config::InferenceCfg;
use anyhow::{anyhow, bail, Result};
use serde_json::{json, Value};
use std::collections::HashSet;
use std::io::Write;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::Semaphore;
use tokio::task::JoinSet;

const SHARD: &str = "predictions.http.jsonl";
const ATTEMPTS: u32 = 6;

struct Server {
    client: reqwest::Client,
    root: String,
    key: Option<String>,
}

/// Why a request failed: once more may help, or not.
enum Failure {
    Again(String),
    Final(String),
}

impl Server {
    fn new(cfg: &InferenceCfg, key: Option<String>) -> Result<Self> {
        let client = reqwest::Client::builder().connect_timeout(Duration::from_secs(10)).timeout(Duration::from_secs(cfg.timeout_sec)).build()?;
        let root = cfg.base_url.trim_end_matches('/').trim_end_matches("/v1").to_string();
        Ok(Self { client, root, key })
    }

    async fn call(&self, path: &str, body: Option<&Value>) -> std::result::Result<Value, Failure> {
        let url = format!("{}{path}", self.root);
        let mut req = match body {
            Some(b) => self.client.post(url).json(b),
            None => self.client.get(url),
        };
        if let Some(k) = &self.key {
            req = req.bearer_auth(k);
        }
        let resp = req.send().await.map_err(|e| Failure::Again(format!("request: {e}")))?;
        let status = resp.status();
        let text = resp.text().await.map_err(|e| Failure::Again(format!("answer: {e}")))?;
        if status.is_success() {
            return serde_json::from_str(&text).map_err(|e| Failure::Final(format!("answer: {e}")));
        }
        let why = format!("HTTP {status}: {}", text.chars().take(300).collect::<String>());
        Err(if status.is_server_error() || status.as_u16() == 429 { Failure::Again(why) } else { Failure::Final(why) })
    }

    async fn ask(&self, path: &str, body: Option<&Value>, cancel: &AtomicBool) -> Result<Value> {
        let mut last = String::new();
        for attempt in 0..ATTEMPTS {
            if attempt > 0 {
                tokio::time::sleep(Duration::from_secs(2u64.pow(attempt))).await;
            }
            if cancel.load(Ordering::Relaxed) {
                bail!("cancelled");
            }
            match self.call(path, body).await {
                Ok(v) => return Ok(v),
                Err(Failure::Again(e)) => last = e,
                Err(Failure::Final(e)) => bail!(e),
            }
        }
        bail!("{ATTEMPTS} attempts: {last}")
    }

    /// The names the server answers to.
    async fn names(&self, cancel: &AtomicBool) -> Result<HashSet<String>> {
        let v = self.ask("/v1/models", None, cancel).await?;
        Ok(v["data"].as_array().into_iter().flatten().filter_map(|m| m["id"].as_str().map(String::from)).collect())
    }
}

/// The request for one prompt, with the decoding of `eval.json`.
fn request(cfg: &Value, model: &str, messages: &Value, json_object: bool) -> Value {
    let g = &cfg["generation"];
    let mut b = json!({
        "model": model, "messages": messages, "max_tokens": cfg["max_new_tokens"], "temperature": 0,
        "chat_template_kwargs": {"enable_thinking": false},
    });
    if g["do_sample"] == true {
        b["temperature"] = g.get("temperature").cloned().unwrap_or(json!(1.0));
        for k in ["top_p", "top_k", "seed"] {
            if !g[k].is_null() {
                b[k] = g[k].clone();
            }
        }
    }
    if !g["repetition_penalty"].is_null() {
        b["repetition_penalty"] = g["repetition_penalty"].clone();
    }
    if json_object {
        b["response_format"] = json!({"type": "json_object"});
    }
    b
}

/// The answer as it is scored: without a closed thinking part.
fn answer(text: &str) -> &str {
    text.split_once("</think>").map_or(text, |(_, rest)| rest).trim()
}

fn lines(path: &Path) -> Vec<Value> {
    let s = std::fs::read_to_string(path).unwrap_or_default();
    s.lines().filter_map(|l| serde_json::from_str(l).ok()).collect()
}

struct Sink {
    out: std::fs::File,
    metrics: std::fs::File,
    done: usize,
}

/// Answers the prompts of an evaluation directory. An interrupted run goes on where it stopped.
/// `progress` is called about every five seconds.
pub async fn run(cfg: &InferenceCfg, key: Option<String>, out: &Path, cancel: Arc<AtomicBool>, progress: impl Fn()) -> Result<()> {
    let eval: Value = serde_json::from_slice(&std::fs::read(out.join("eval.json"))?)?;
    let prompts = lines(&out.join("prompts.jsonl"));
    let shard = out.join(SHARD);
    let have: HashSet<(String, String)> = lines(&shard).iter().filter_map(|r| Some((r["model"].as_str()?.to_string(), r["id"].as_str()?.to_string()))).collect();
    let server = Arc::new(Server::new(cfg, key)?);
    let append = |p: &Path| std::fs::OpenOptions::new().create(true).append(true).open(p);
    let sink = Arc::new(Mutex::new(Sink { out: append(&shard)?, metrics: append(&out.join("metrics.jsonl"))?, done: have.len() }));

    let mut listed = server.names(&cancel).await?;
    let mut lent = vec![];
    let mut work = vec![];
    let models = eval["models"].as_array().cloned().unwrap_or_default();
    let mut ready = Ok(());
    for m in &models {
        let name = m["name"].as_str().unwrap_or("").to_string();
        let served = match m["adapter"].as_str() {
            None => cfg.base_model.clone(),
            Some(dir) => {
                if !listed.contains(&name) {
                    if let Err(e) = server.ask("/v1/load_lora_adapter", Some(&json!({"lora_name": name, "lora_path": dir})), &cancel).await {
                        ready = Err(anyhow!("the inference server does not take adapter {name}: {e}"));
                        break;
                    }
                    listed.insert(name.clone());
                    lent.push(name.clone());
                }
                name.clone()
            }
        };
        for p in &prompts {
            let id = p["id"].as_str().unwrap_or("").to_string();
            if !have.contains(&(name.clone(), id.clone())) {
                work.push((name.clone(), id, request(&eval, &served, &p["messages"], cfg.json_object)));
            }
        }
    }
    let result = match ready {
        Ok(()) => answer_all(&server, cfg.concurrency.max(1), work, &sink, &cancel, progress).await,
        Err(e) => Err(e),
    };
    for name in lent {
        if let Err(e) = server.ask("/v1/unload_lora_adapter", Some(&json!({"lora_name": name})), &AtomicBool::new(false)).await {
            tracing::warn!("adapter {name} stays loaded on the inference server: {e}");
        }
    }
    result?;
    std::fs::copy(&shard, out.join("predictions.jsonl"))?;
    Ok(())
}

async fn answer_all(server: &Arc<Server>, at_once: usize, work: Vec<(String, String, Value)>, sink: &Arc<Mutex<Sink>>, cancel: &Arc<AtomicBool>, progress: impl Fn()) -> Result<()> {
    let room = Arc::new(Semaphore::new(at_once));
    let mut tasks = JoinSet::new();
    for (model, id, body) in work {
        let (server, room, sink, cancel) = (server.clone(), room.clone(), sink.clone(), cancel.clone());
        tasks.spawn(async move {
            let _permit = room.acquire().await?;
            let start = Instant::now();
            let v = server.ask("/v1/chat/completions", Some(&body), &cancel).await.map_err(|e| anyhow!("{model}, {id}: {e}"))?;
            let text = v.pointer("/choices/0/message/content").and_then(Value::as_str).unwrap_or("");
            let row = json!({"id": id, "model": model, "text": answer(text), "tokens": v.pointer("/usage/completion_tokens"), "seconds": start.elapsed().as_secs_f64() / at_once as f64});
            let mut s = sink.lock().unwrap();
            writeln!(s.out, "{row}")?;
            s.done += 1;
            let time = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?.as_secs_f64();
            let step = json!({"kind": "train", "step": s.done, "done": s.done, "model": model, "time": time});
            writeln!(s.metrics, "{step}")?;
            Ok::<_, anyhow::Error>(())
        });
    }
    let mut tick = tokio::time::interval(Duration::from_secs(5));
    loop {
        tokio::select! {
            done = tasks.join_next() => match done {
                None => return Ok(()),
                // Dropping the set ends the other requests.
                Some(r) => r??,
            },
            _ = tick.tick() => {
                progress();
                if cancel.load(Ordering::Relaxed) {
                    bail!("cancelled");
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::extract::State;
    use axum::http::StatusCode;
    use axum::routing::{get, post};
    use axum::{Json, Router};

    #[derive(Default)]
    struct Fake {
        loaded: Vec<String>,
        unloaded: Vec<String>,
        asked: Vec<Value>,
        now: usize,
        most: usize,
    }
    type Shared = Arc<Mutex<Fake>>;

    async fn chat(State(f): State<Shared>, Json(b): Json<Value>) -> (StatusCode, Json<Value>) {
        let first = {
            let mut f = f.lock().unwrap();
            f.asked.push(b.clone());
            f.now += 1;
            f.most = f.most.max(f.now);
            f.asked.len() == 1
        };
        tokio::time::sleep(Duration::from_millis(30)).await;
        f.lock().unwrap().now -= 1;
        if first {
            return (StatusCode::SERVICE_UNAVAILABLE, Json(json!({"message": "full"})));
        }
        let text = format!("<think></think>\n{{\"by\":{}}}", b["model"]);
        (StatusCode::OK, Json(json!({"choices": [{"message": {"content": text}}], "usage": {"completion_tokens": 7}})))
    }

    async fn serve(f: Shared) -> String {
        let app = Router::new()
            .route("/v1/models", get(|| async { Json(json!({"data": [{"id": "qwen"}]})) }))
            .route("/v1/chat/completions", post(chat))
            .route("/v1/load_lora_adapter", post(|State(f): State<Shared>, Json(b): Json<Value>| async move {
                f.lock().unwrap().loaded.push(b["lora_path"].as_str().unwrap().into());
                Json(json!({}))
            }))
            .route("/v1/unload_lora_adapter", post(|State(f): State<Shared>, Json(b): Json<Value>| async move {
                f.lock().unwrap().unloaded.push(b["lora_name"].as_str().unwrap().into());
                Json(json!({}))
            }))
            .with_state(f);
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let at = format!("http://{}/v1", l.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(l, app).await });
        at
    }

    #[tokio::test]
    async fn prompts_are_answered_at_once_and_a_second_run_asks_only_for_the_rest() {
        let dir = std::env::temp_dir().join(format!("forge-infer-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let prompts: String = (0..6).map(|i| json!({"id": format!("p{i}"), "messages": [{"role": "user", "content": "x"}]}).to_string() + "\n").collect();
        std::fs::write(dir.join("prompts.jsonl"), prompts).unwrap();
        let eval = json!({"max_new_tokens": 64, "generation": null, "models": [{"name": "base", "adapter": null}, {"name": "run-1", "adapter": "/runs/1/adapter"}]});
        std::fs::write(dir.join("eval.json"), eval.to_string()).unwrap();
        // One answer is there from a run that was interrupted.
        std::fs::write(dir.join(SHARD), "{\"id\":\"p0\",\"model\":\"base\",\"text\":\"old\",\"tokens\":1,\"seconds\":1}\n").unwrap();
        let f = Shared::default();
        let cfg = InferenceCfg { base_url: serve(f.clone()).await, base_model: "qwen".into(), concurrency: 4, ..Default::default() };
        run(&cfg, None, &dir, Arc::default(), || ()).await.unwrap();
        let rows = lines(&dir.join("predictions.jsonl"));
        assert_eq!(rows.len(), 12);
        assert!(rows.iter().any(|r| r["model"] == "base" && r["text"] == "{\"by\":\"qwen\"}"));
        assert_eq!(rows.iter().filter(|r| r["model"] == "run-1" && r["text"] == "{\"by\":\"run-1\"}").count(), 6);
        let f = f.lock().unwrap();
        // 11 answers and the one refused at first; never more than four at once.
        assert_eq!((f.asked.len(), f.most), (12, 4));
        assert_eq!((f.loaded.as_slice(), f.unloaded.as_slice()), (&["/runs/1/adapter".to_string()][..], &["run-1".to_string()][..]));
        assert_eq!(f.asked[0]["chat_template_kwargs"]["enable_thinking"], false);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
