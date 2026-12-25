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
            let v: Value = serde_json::from_str(&text).map_err(|e| Failure::Final(format!("answer: {e}")))?;
            return match cut_off(&v) {
                Some(why) => Err(Failure::Again(format!("the answer was cut off: {why}"))),
                None => Ok(v),
            };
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

    /// Waits up to 30 minutes until the server lists its models again (after a restart).
    async fn wait_ready(&self, cancel: &AtomicBool) -> Result<()> {
        let until = Instant::now() + Duration::from_secs(1800);
        loop {
            if cancel.load(Ordering::Relaxed) {
                bail!("cancelled");
            }
            match self.call("/v1/models", None).await {
                Ok(_) => return Ok(()),
                Err(Failure::Again(e) | Failure::Final(e)) if Instant::now() >= until => bail!("the inference server is not back: {e}"),
                Err(_) => tokio::time::sleep(Duration::from_secs(10)).await,
            }
        }
    }

    /// The names the server answers to, each with the directory it was loaded from (`root`).
    async fn names(&self, cancel: &AtomicBool) -> Result<Vec<(String, String)>> {
        let v = self.ask("/v1/models", None, cancel).await?;
        Ok(v["data"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|m| Some((m["id"].as_str()?.to_string(), m["root"].as_str().unwrap_or("").to_string())))
            .collect())
    }
}

/// Why the server ended an answer before the model did. A server that stops answers the requests it
/// is working on with what they have so far, status 200 and the finish reason `abort`.
fn cut_off(v: &Value) -> Option<&str> {
    v.pointer("/choices/0/finish_reason").and_then(Value::as_str).filter(|r| !matches!(*r, "stop" | "length"))
}

/// The same directory, however it is written.
fn same_dir(a: &str, b: &str) -> bool {
    let canon = |s: &str| std::fs::canonicalize(s).unwrap_or_else(|_| Path::new(s.trim_end_matches('/')).to_path_buf());
    !a.is_empty() && !b.is_empty() && canon(a) == canon(b)
}

/// How often a model is taken up again after the server lost it.
const ROUNDS: u32 = 5;

/// A failure that a restart or a dropped adapter explains: the model is unknown, or the server
/// did not answer through all attempts.
fn lost(e: &anyhow::Error) -> bool {
    let s = e.to_string();
    s.contains("HTTP 404") || s.contains(&format!("{ATTEMPTS} attempts"))
}

/// The name to send for a model, and the adapter name to hand back afterwards if we loaded it.
async fn serve_model(server: &Server, cfg: &InferenceCfg, m: &Value, name: &str, cancel: &AtomicBool) -> Result<(String, Option<String>)> {
    let Some(dir) = m["adapter"].as_str() else { return Ok((cfg.base_model.clone(), None)) };
    let listed = server.names(cancel).await?;
    // An adapter the server already holds, under our name or loaded from the same directory.
    if let Some((id, _)) = listed.iter().find(|(id, root)| id == name || same_dir(root, dir)) {
        return Ok((id.clone(), None));
    }
    server
        .ask("/v1/load_lora_adapter", Some(&json!({"lora_name": name, "lora_path": dir})), cancel)
        .await
        .map_err(|e| anyhow!("the inference server does not take adapter {name}: {e}"))?;
    Ok((name.to_string(), Some(name.to_string())))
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

    // One model at a time, so that at most one adapter of ours occupies the server at once.
    let models = eval["models"].as_array().cloned().unwrap_or_default();
    for m in &models {
        let name = m["name"].as_str().unwrap_or("").to_string();
        let mut rounds = 0;
        loop {
            let have: HashSet<String> = lines(&shard).iter().filter(|r| r["model"] == name.as_str()).filter_map(|r| r["id"].as_str().map(String::from)).collect();
            let todo: Vec<&Value> = prompts.iter().filter(|p| !have.contains(p["id"].as_str().unwrap_or(""))).collect();
            if todo.is_empty() {
                break;
            }
            let (served, lent) = serve_model(&server, cfg, m, &name, &cancel).await?;
            let work = todo.iter().map(|p| (name.clone(), p["id"].as_str().unwrap_or("").to_string(), request(&eval, &served, &p["messages"], cfg.json_object))).collect();
            let result = answer_all(&server, cfg.concurrency.max(1), work, &sink, &cancel, &progress).await;
            if let Some(name) = lent {
                if let Err(e) = server.ask("/v1/unload_lora_adapter", Some(&json!({"lora_name": name})), &AtomicBool::new(false)).await {
                    tracing::warn!("adapter {name} stays loaded on the inference server: {e}");
                }
            }
            match result {
                Ok(()) => break,
                // The server restarted or dropped the adapter: wait until it answers, load again, go on.
                Err(e) if rounds < ROUNDS && !cancel.load(Ordering::Relaxed) && lost(&e) => {
                    rounds += 1;
                    tracing::warn!("{name}: the inference server lost the model ({e}); round {rounds} of {ROUNDS}");
                    server.wait_ready(&cancel).await?;
                }
                Err(e) => return Err(e),
            }
        }
    }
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
        forgot: bool,
        aborted: bool,
    }
    type Shared = Arc<Mutex<Fake>>;

    async fn chat(State(f): State<Shared>, Json(b): Json<Value>) -> (StatusCode, Json<Value>) {
        let (first, forget, abort) = {
            let mut f = f.lock().unwrap();
            f.asked.push(b.clone());
            f.now += 1;
            f.most = f.most.max(f.now);
            // Once, in the middle of run-1, the server behaves as after a restart.
            let forget = b["model"] == "run-1" && !f.forgot && f.asked.len() >= 9;
            f.forgot |= forget;
            // Once, an answer is cut off as by a server that stops.
            let abort = !f.aborted && f.asked.len() == 3;
            f.aborted |= abort;
            (f.asked.len() == 1, forget, abort)
        };
        // Counted down also when the client abandons the request and the handler is dropped.
        struct Leave(Shared);
        impl Drop for Leave {
            fn drop(&mut self) {
                self.0.lock().unwrap().now -= 1;
            }
        }
        let leave = Leave(f.clone());
        tokio::time::sleep(Duration::from_millis(30)).await;
        drop(leave);
        if first {
            return (StatusCode::SERVICE_UNAVAILABLE, Json(json!({"message": "full"})));
        }
        if forget {
            return (StatusCode::NOT_FOUND, Json(json!({"message": "the model `run-1` does not exist"})));
        }
        if abort {
            return (StatusCode::OK, Json(json!({"choices": [{"message": {"content": "{\"by\":"}, "finish_reason": "abort"}], "usage": {"completion_tokens": 2}})));
        }
        let text = format!("<think></think>\n{{\"by\":{}}}", b["model"]);
        (StatusCode::OK, Json(json!({"choices": [{"message": {"content": text}, "finish_reason": "stop"}], "usage": {"completion_tokens": 7}})))
    }

    async fn serve(f: Shared) -> String {
        let app = Router::new()
            .route("/v1/models", get(|| async { Json(json!({"data": [{"id": "qwen", "root": "/models/qwen"}, {"id": "t9", "root": "/runs/9/adapter/", "parent": "qwen"}]})) }))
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
    async fn prompts_are_answered_at_once_held_adapters_are_reused_lost_ones_reloaded_and_a_second_run_asks_only_for_the_rest() {
        let dir = std::env::temp_dir().join(format!("forge-infer-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let prompts: String = (0..6).map(|i| json!({"id": format!("p{i}"), "messages": [{"role": "user", "content": "x"}]}).to_string() + "\n").collect();
        std::fs::write(dir.join("prompts.jsonl"), prompts).unwrap();
        let eval = json!({"max_new_tokens": 64, "generation": null, "models": [{"name": "base", "adapter": null}, {"name": "run-1", "adapter": "/runs/1/adapter"}, {"name": "run-9", "adapter": "/runs/9/adapter"}]});
        std::fs::write(dir.join("eval.json"), eval.to_string()).unwrap();
        // One answer is there from a run that was interrupted.
        std::fs::write(dir.join(SHARD), "{\"id\":\"p0\",\"model\":\"base\",\"text\":\"old\",\"tokens\":1,\"seconds\":1}\n").unwrap();
        let f = Shared::default();
        let cfg = InferenceCfg { base_url: serve(f.clone()).await, base_model: "qwen".into(), concurrency: 4, ..Default::default() };
        run(&cfg, None, &dir, Arc::default(), || ()).await.unwrap();
        let rows = lines(&dir.join("predictions.jsonl"));
        assert_eq!(rows.len(), 18);
        // The answer that was cut off is not kept; its request came again.
        assert!(rows.iter().all(|r| r["text"] != "{\"by\":"));
        assert!(rows.iter().any(|r| r["model"] == "base" && r["text"] == "{\"by\":\"qwen\"}"));
        assert_eq!(rows.iter().filter(|r| r["model"] == "run-1" && r["text"] == "{\"by\":\"run-1\"}").count(), 6);
        // The server already holds run-9's adapter as t9: it is used under that name, not loaded again.
        assert_eq!(rows.iter().filter(|r| r["model"] == "run-9" && r["text"] == "{\"by\":\"t9\"}").count(), 6);
        let f = f.lock().unwrap();
        // Never more than four at once; the one refused at first and the lost run-1 come again.
        assert!(f.forgot && f.aborted && f.most == 4 && f.asked.len() >= 20, "forgot {} most {} asked {}", f.forgot, f.most, f.asked.len());
        // run-1 is loaded again after the loss and handed back both times.
        let run1 = "/runs/1/adapter".to_string();
        assert_eq!((f.loaded.as_slice(), f.unloaded.as_slice()), (&[run1.clone(), run1][..], &["run-1".to_string(), "run-1".to_string()][..]));
        assert_eq!(f.asked[0]["chat_template_kwargs"]["enable_thinking"], false);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
