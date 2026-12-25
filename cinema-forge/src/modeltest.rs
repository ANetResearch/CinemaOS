//! Model test: try the base model and trained adapters from the console.
//!
//! A test server (`cinema-model/training/test_server.py`) holds the base model
//! on one GPU and attaches adapters on request. It is started on demand (by
//! the first test or the Load button), listens on 127.0.0.1 with a token
//! generated at each start, serves one generation at a time, and exits by
//! itself after `[test].idle_minutes` without requests, which releases the card.
//!
//! Card choice: a permitted card with at least `[test].min_free_gib` free on
//! which every process belongs to a Forge job (a card shared with a Forge
//! training or evaluation job is acceptable; a card with any process of
//! another tenant is never used). Empty cards are preferred.
//!
//! A test runs in the background; the console polls its events (loading,
//! start, tick, done, check, end), so the page works through any proxy.
//! Finished tests are stored in the `tests` table with their timing,
//! token counts and the structured check of the output.

use crate::db;
use crate::jobs::signal_group;
use crate::state::Ctx;
use anyhow::{anyhow, bail, Result};
use cinema_ir::registry::Registry;
use rusqlite::params;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Worker {
    pub pgid: i64,
    pub port: u16,
    pub token: String,
    pub gpu: u32,
    pub cap_gib: f64,
    pub started: String,
}

struct Live {
    events: Vec<Value>,
    finished: bool,
    cancel: bool,
    born: Instant,
    t_start: f64,
    t_first: Option<f64>,
    prompt_tokens: u64,
    tokens: u64,
}

static WORKER: Mutex<Option<Worker>> = Mutex::new(None);
static STARTING: AtomicBool = AtomicBool::new(false);
static LIVE: Mutex<BTreeMap<String, Live>> = Mutex::new(BTreeMap::new());
static EVAL_CACHE: OnceLock<Mutex<HashMap<String, Arc<Vec<Value>>>>> = OnceLock::new();

const TASKS: [&str; 12] = ["C01", "C02", "C03", "C04", "C05", "C06", "C07", "C08", "C09", "C10", "C11", "C12"];

fn epoch() -> f64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0)
}

fn alive(pgid: i64) -> bool {
    pgid > 1 && unsafe { libc::kill(-(pgid as i32), 0) } == 0
}

fn worker_file(ctx: &Ctx) -> PathBuf {
    ctx.cfg.dir("test").join("worker.json")
}

/// Re-attach to a test server left by the previous service process.
pub fn recover(ctx: &Ctx) {
    let p = worker_file(ctx);
    let Ok(s) = std::fs::read_to_string(&p) else { return };
    match serde_json::from_str::<Worker>(&s) {
        Ok(w) if alive(w.pgid) => {
            tracing::info!("test server re-attached (pgid {}, GPU {})", w.pgid, w.gpu);
            *WORKER.lock().unwrap() = Some(w);
        }
        _ => {
            let _ = std::fs::remove_file(&p);
        }
    }
}

fn current() -> Option<Worker> {
    let mut g = WORKER.lock().unwrap();
    match g.clone() {
        Some(w) if alive(w.pgid) => Some(w),
        Some(_) => {
            *g = None;
            None
        }
        None => None,
    }
}

/// Pgids of Forge jobs that are running now.
fn forge_groups(ctx: &Ctx) -> HashSet<i64> {
    ctx.with_db(|c| db::jobs(c, None, 500))
        .unwrap_or_default()
        .into_iter()
        .filter(|j| j.status == "running" || j.status == "starting")
        .filter_map(|j| j.pgid)
        .collect()
}

async fn smi(args: &[&str]) -> String {
    tokio::process::Command::new("nvidia-smi")
        .args(args)
        .output()
        .await
        .map(|o| String::from_utf8_lossy(&o.stdout).to_string())
        .unwrap_or_default()
}

/// Parent of a process, from /proc.
fn ppid(pid: i32) -> Option<i32> {
    let s = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    s.rsplit_once(')')?.1.split_whitespace().nth(1)?.parse().ok()
}

/// Whether a process belongs to a Forge job: it or one of its ancestors is
/// in a job's process group (torchrun starts its workers in new sessions).
fn owned(pid: i32, ours: &HashSet<i64>) -> bool {
    let mut p = pid;
    for _ in 0..12 {
        if p <= 1 {
            return false;
        }
        let g = unsafe { libc::getpgid(p) };
        if g > 0 && ours.contains(&(g as i64)) {
            return true;
        }
        match ppid(p) {
            Some(q) => p = q,
            None => return false,
        }
    }
    false
}

/// The card for the test server and its memory cap in GiB.
async fn choose_gpu(ctx: &Ctx) -> Result<(u32, f64)> {
    let cards = smi(&["--query-gpu=index,uuid,memory.used,memory.total", "--format=csv,noheader,nounits"]).await;
    let apps = smi(&["--query-compute-apps=gpu_uuid,pid", "--format=csv,noheader"]).await;
    let ours = forge_groups(ctx);
    let t = &ctx.cfg.test;
    let mut best: Option<(bool, f64, u32)> = None;
    let mut notes = vec![];
    for line in cards.lines() {
        let f: Vec<&str> = line.split(',').map(str::trim).collect();
        if f.len() < 4 {
            continue;
        }
        let Ok(index) = f[0].parse::<u32>() else { continue };
        if !ctx.cfg.gpu.allowed.contains(&index) {
            continue;
        }
        let used: f64 = f[2].parse().unwrap_or(f64::MAX);
        let total: f64 = f[3].parse().unwrap_or(0.0);
        let pids: Vec<i32> = apps
            .lines()
            .filter(|l| l.starts_with(f[1]))
            .filter_map(|l| l.split(',').nth(1).and_then(|p| p.trim().parse().ok()))
            .collect();
        let foreign = pids.iter().any(|&p| !owned(p, &ours));
        let free = (total - used) / 1024.0;
        if foreign {
            notes.push(format!("GPU {index}: another tenant's process"));
            continue;
        }
        if free < t.min_free_gib {
            notes.push(format!("GPU {index}: {free:.0} GiB free"));
            continue;
        }
        let key = (pids.is_empty(), free, index);
        if best.map(|b| (key.0, key.1) > (b.0, b.1)).unwrap_or(true) {
            best = Some(key);
        }
    }
    let (_, free, index) = best.ok_or_else(|| anyhow!("no permitted GPU has {:.0} GiB free without other tenants ({})", t.min_free_gib, notes.join("; ")))?;
    Ok((index, t.mem_gib.min(free - 8.0)))
}

pub async fn start(ctx: &Arc<Ctx>) -> Result<Worker> {
    if let Some(w) = current() {
        return Ok(w);
    }
    if STARTING.swap(true, Ordering::SeqCst) {
        bail!("the test server is already starting");
    }
    let r = start_inner(ctx).await;
    STARTING.store(false, Ordering::SeqCst);
    r
}

async fn start_inner(ctx: &Arc<Ctx>) -> Result<Worker> {
    let (gpu, cap) = choose_gpu(ctx).await?;
    if cap < 26.0 {
        bail!("GPU {gpu} leaves only {cap:.0} GiB for the test server");
    }
    let port = std::net::TcpListener::bind("127.0.0.1:0")?.local_addr()?.port();
    let token = hex::encode(rand::random::<[u8; 16]>());
    let dir = ctx.cfg.dir("test");
    std::fs::create_dir_all(&dir)?;
    let log = std::fs::OpenOptions::new().create(true).append(true).open(dir.join("worker.log"))?;
    let script = ctx.cfg.repo_dir.join("cinema-model/training/test_server.py");
    let mut cmd = tokio::process::Command::new(&ctx.cfg.python);
    cmd.arg(&script)
        .arg("--base-model")
        .arg(&ctx.cfg.base_model)
        .arg("--runs-dir")
        .arg(ctx.cfg.dir("runs"))
        .args(["--port", &port.to_string(), "--idle-minutes", &ctx.cfg.test.idle_minutes.to_string()])
        .env("CUDA_VISIBLE_DEVICES", gpu.to_string())
        .env("FORGE_MEM_CAP_GIB", format!("{cap:.1}"))
        .env("FORGE_TEST_TOKEN", &token)
        .env("PYTORCH_CUDA_ALLOC_CONF", "expandable_segments:True")
        .env("PYTHONUNBUFFERED", "1")
        .env("TOKENIZERS_PARALLELISM", "false")
        .env("HF_HUB_OFFLINE", "1")
        .env("USE_HUB_KERNELS", "NO")
        .env("OMP_NUM_THREADS", "8")
        .stdin(std::process::Stdio::null())
        .stdout(log.try_clone()?)
        .stderr(log)
        .process_group(0)
        .kill_on_drop(false);
    let child = cmd.spawn()?;
    let pgid = child.id().ok_or_else(|| anyhow!("test server did not start"))? as i64;
    drop(child);
    let w = Worker { pgid, port, token, gpu, cap_gib: (cap * 10.0).round() / 10.0, started: db::now() };
    let p = worker_file(ctx);
    std::fs::write(&p, serde_json::to_string(&w)?)?;
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o600));
    }
    tracing::info!("test server started: pgid {pgid}, GPU {gpu}, cap {cap:.1} GiB");
    *WORKER.lock().unwrap() = Some(w.clone());
    Ok(w)
}

pub fn stop(ctx: &Ctx) -> bool {
    let w = WORKER.lock().unwrap().take();
    let _ = std::fs::remove_file(worker_file(ctx));
    match w {
        Some(w) => {
            signal_group(w.pgid, libc::SIGTERM);
            tracing::info!("test server stopped (pgid {})", w.pgid);
            true
        }
        None => false,
    }
}

async fn health(w: &Worker) -> Option<Value> {
    let c = reqwest::Client::builder().timeout(Duration::from_secs(4)).build().ok()?;
    let r = c.get(format!("http://127.0.0.1:{}/health", w.port)).header("X-Forge-Token", &w.token).send().await.ok()?;
    r.json::<Value>().await.ok()
}

fn running_id() -> Option<String> {
    LIVE.lock().unwrap().iter().find(|(_, l)| !l.finished).map(|(k, _)| k.clone())
}

/// Base model, final adapters and checkpoints of training runs.
fn models(ctx: &Ctx) -> Vec<Value> {
    let mut v = vec![json!({"id": "base", "label": "Base model (no adapter)", "kind": "base"})];
    let runs = ctx.with_db(|c| db::jobs(c, Some("train"), 200)).unwrap_or_default();
    for j in runs.into_iter().filter(|j| j.status == "succeeded" || j.status == "running") {
        let dir = ctx.cfg.dir("runs").join(&j.id);
        if dir.join("adapter/adapter_config.json").exists() {
            v.push(json!({"id": j.id, "label": format!("{} · final adapter", j.name), "kind": "adapter", "run": j.id, "status": j.status, "created": j.created}));
        }
        let mut cps: Vec<u64> = std::fs::read_dir(&dir)
            .map(|rd| {
                rd.filter_map(|e| e.ok())
                    .filter_map(|e| e.file_name().to_str().and_then(|n| n.strip_prefix("checkpoint-")).and_then(|n| n.parse().ok()))
                    .filter(|n| dir.join(format!("checkpoint-{n}/adapter_config.json")).exists())
                    .collect()
            })
            .unwrap_or_default();
        cps.sort_unstable_by(|a, b| b.cmp(a));
        for n in cps {
            v.push(json!({"id": format!("{}/checkpoint-{n}", j.id), "label": format!("{} · checkpoint {n}", j.name), "kind": "checkpoint", "run": j.id, "status": j.status, "created": j.created}));
        }
    }
    v
}

fn adapter_path(ctx: &Ctx, id: &str) -> Result<Option<PathBuf>> {
    if id == "base" {
        return Ok(None);
    }
    let (run, sub) = match id.split_once('/') {
        Some((r, s)) => (r, s.to_string()),
        None => (id, "adapter".to_string()),
    };
    let ok_run = !run.is_empty() && run.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');
    let ok_sub = sub == "adapter" || sub.strip_prefix("checkpoint-").map(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit())).unwrap_or(false);
    if !ok_run || !ok_sub {
        bail!("unknown model {id}");
    }
    let j = ctx.try_db(|c| db::job(c, run))?.ok_or_else(|| anyhow!("training run {run} not found"))?;
    if j.kind != "train" {
        bail!("{run} is not a training run");
    }
    let p = ctx.cfg.dir("runs").join(run).join(&sub);
    if !p.join("adapter_config.json").exists() {
        bail!("{id} has no adapter yet");
    }
    Ok(Some(p))
}

pub async fn status(ctx: &Ctx) -> Value {
    let server = match current() {
        None => json!({"state": if STARTING.load(Ordering::SeqCst) { "starting" } else { "stopped" }}),
        Some(w) => {
            let h = health(&w).await;
            let state = h.as_ref().and_then(|h| h["state"].as_str()).unwrap_or("starting").to_string();
            json!({"state": state, "gpu": w.gpu, "cap_gib": w.cap_gib, "started": w.started, "health": h})
        }
    };
    json!({
        "server": server,
        "models": models(ctx),
        "running": running_id(),
        "config": {"idle_minutes": ctx.cfg.test.idle_minutes, "min_free_gib": ctx.cfg.test.min_free_gib, "mem_gib": ctx.cfg.test.mem_gib, "allowed": ctx.cfg.gpu.allowed},
    })
}

#[derive(Debug, Deserialize)]
pub struct TestReq {
    pub model: String,
    pub task: String,
    #[serde(default)]
    pub input: Value,
    #[serde(default)]
    pub messages: Option<Vec<Value>>,
    #[serde(default)]
    pub max_new_tokens: Option<u32>,
    #[serde(default)]
    pub generation: Option<Value>,
    #[serde(default)]
    pub source: Option<Value>,
}

/// C01 inputs name their target family; the card is taken from the registry
/// when the request leaves it out, as in the training data.
fn fill_family_card(input: &mut Value, reg: &Registry) {
    if input.get("family_card").map(|c| c.is_object()).unwrap_or(false) {
        return;
    }
    let fam = input["target"]["family"].as_str().map(str::to_string);
    if let (Some(f), Some(obj)) = (fam.and_then(|f| reg.family(&f).map(|x| x.card())), input.as_object_mut()) {
        obj.insert("family_card".into(), f);
    }
}

pub fn begin(ctx: Arc<Ctx>, r: TestReq) -> Result<String> {
    if let Some(id) = running_id() {
        bail!("test {id} is still running");
    }
    let task = r.task.trim().to_uppercase();
    if !TASKS.contains(&task.as_str()) {
        bail!("unknown task {task}");
    }
    let adapter = adapter_path(&ctx, &r.model)?;
    let mut input = r.input.clone();
    let messages = match r.messages.filter(|m| !m.is_empty()) {
        Some(m) => m,
        None => {
            if !input.is_object() {
                bail!("input must be a JSON object");
            }
            if task == "C01" {
                fill_family_card(&mut input, &ctx.registry());
            }
            vec![
                json!({"role": "system", "content": cinema_ir::SYSTEM_PROMPT}),
                json!({"role": "user", "content": cinema_ir::user_message(&task, &input)}),
            ]
        }
    };
    let max_new = r.max_new_tokens.unwrap_or(8192).clamp(16, 16384);
    let id = db::new_id("test");
    {
        let mut live = LIVE.lock().unwrap();
        let done: Vec<String> = live.iter().filter(|(_, l)| l.finished && l.born.elapsed() > Duration::from_secs(1800)).map(|(k, _)| k.clone()).collect();
        for k in done {
            live.remove(&k);
        }
        live.insert(id.clone(), Live { events: vec![], finished: false, cancel: false, born: Instant::now(), t_start: epoch(), t_first: None, prompt_tokens: 0, tokens: 0 });
    }
    let req = json!({"model": r.model, "task": task, "input": input, "messages": messages, "max_new_tokens": max_new, "generation": r.generation, "source": r.source});
    let id2 = id.clone();
    tokio::spawn(async move {
        let out = run(&ctx, &id2, adapter, &req).await;
        let (status, err) = match &out {
            Ok(s) => (s.clone(), None),
            Err(e) => ("failed".to_string(), Some(e.to_string())),
        };
        if let Some(e) = &err {
            push(&id2, json!({"event": "error", "error": e}));
        }
        record(&ctx, &id2, &req, &status, err.as_deref());
        push(&id2, json!({"event": "end", "status": status}));
        if let Some(l) = LIVE.lock().unwrap().get_mut(&id2) {
            l.finished = true;
        }
    });
    Ok(id)
}

fn push(id: &str, ev: Value) {
    let mut live = LIVE.lock().unwrap();
    let Some(l) = live.get_mut(id) else { return };
    match ev["event"].as_str() {
        Some("start") => {
            l.prompt_tokens = ev["prompt_tokens"].as_u64().unwrap_or(0);
            l.t_start = ev["t"].as_f64().unwrap_or(l.t_start);
        }
        Some("tick") | Some("done") => {
            let n = ev["tokens"].as_u64().or(ev["completion_tokens"].as_u64()).unwrap_or(l.tokens);
            if l.t_first.is_none() && n > 0 {
                l.t_first = ev["ttft"].as_f64().map(|t| l.t_start + t).or(Some(epoch()));
            }
            l.tokens = n;
        }
        _ => {}
    }
    let mut ev = ev;
    ev["seq"] = json!(l.events.len());
    ev["at"] = json!(epoch());
    l.events.push(ev);
}

fn cancelled(id: &str) -> bool {
    LIVE.lock().unwrap().get(id).map(|l| l.cancel).unwrap_or(true)
}

pub fn cancel(id: &str) -> Result<()> {
    let mut live = LIVE.lock().unwrap();
    let l = live.get_mut(id).ok_or_else(|| anyhow!("test {id} is not running"))?;
    l.cancel = true;
    Ok(())
}

async fn run(ctx: &Arc<Ctx>, id: &str, adapter: Option<PathBuf>, req: &Value) -> Result<String> {
    let w = match current() {
        Some(w) => w,
        None => {
            push(id, json!({"event": "loading", "stage": "starting"}));
            start(ctx).await?
        }
    };
    let t0 = Instant::now();
    let mut last = 0u64;
    loop {
        if cancelled(id) {
            return Ok("cancelled".into());
        }
        match health(&w).await {
            Some(h) if h["state"] == "ready" => break,
            Some(h) if h["state"] == "failed" => bail!("the test server could not load the model: {}", h["error"].as_str().unwrap_or("see test/worker.log")),
            None if !alive(w.pgid) => bail!("the test server exited; see test/worker.log"),
            _ => {}
        }
        if t0.elapsed() > Duration::from_secs(1200) {
            bail!("the model did not load within 20 minutes");
        }
        let s = t0.elapsed().as_secs();
        if s >= last {
            push(id, json!({"event": "loading", "stage": "model", "gpu": w.gpu, "elapsed": s}));
            last = s + 3;
        }
        tokio::time::sleep(Duration::from_millis(1500)).await;
    }
    push(id, json!({"event": "ready", "gpu": w.gpu}));
    let body = json!({
        "model": req["model"], "adapter": adapter.map(|p| p.to_string_lossy().to_string()),
        "messages": req["messages"], "max_new_tokens": req["max_new_tokens"], "generation": req["generation"],
    });
    let client = reqwest::Client::builder().connect_timeout(Duration::from_secs(10)).timeout(Duration::from_secs(3600)).build()?;
    let mut resp = client.post(format!("http://127.0.0.1:{}/generate", w.port)).header("X-Forge-Token", &w.token).json(&body).send().await?;
    if !resp.status().is_success() {
        let t = resp.text().await.unwrap_or_default();
        bail!("test server answered: {t}");
    }
    let mut buf: Vec<u8> = vec![];
    let mut done: Option<Value> = None;
    let mut cancel_sent = false;
    while let Some(chunk) = resp.chunk().await? {
        buf.extend_from_slice(&chunk);
        while let Some(pos) = buf.iter().position(|b| *b == b'\n') {
            let line: Vec<u8> = buf.drain(..=pos).collect();
            let Ok(ev) = serde_json::from_slice::<Value>(&line) else { continue };
            match ev["event"].as_str() {
                Some("done") => done = Some(ev.clone()),
                Some("error") => bail!("{}", ev["error"].as_str().unwrap_or("generation failed")),
                _ => {}
            }
            let mut ev = ev;
            ev["gpu"] = json!(w.gpu);
            push(id, ev);
        }
        if !cancel_sent && cancelled(id) {
            let _ = client.post(format!("http://127.0.0.1:{}/cancel", w.port)).header("X-Forge-Token", &w.token).json(&json!({})).send().await;
            cancel_sent = true;
        }
    }
    let d = done.ok_or_else(|| anyhow!("the generation ended without a result"))?;
    let text = d["text"].as_str().unwrap_or("");
    let chk = check(req["task"].as_str().unwrap_or(""), &req["input"], text, &ctx.registry());
    let mut ev = json!({"event": "check"});
    for (k, v) in chk.as_object().cloned().unwrap_or_default() {
        ev[k] = v;
    }
    push(id, ev);
    Ok(if d["finish"] == "cancelled" { "cancelled".into() } else { "succeeded".into() })
}

/// Structured check of one output: strict and recovered JSON parse, the
/// Cinema Validator report, and the rendered or resolved form per task.
pub fn check(task: &str, input: &Value, text: &str, reg: &Registry) -> Value {
    let body = match text.split_once("</think>") {
        Some((_, b)) => b.trim(),
        None => text.trim(),
    };
    let strict = serde_json::from_str::<Value>(body).ok().filter(Value::is_object);
    let parsed = strict.clone().or_else(|| crate::teacher::parse_json(body));
    let report = cinema_ir::validate::validate(task, input, parsed.as_ref().unwrap_or(&Value::Null), reg);
    let mut out = json!({
        "json_strict": strict.is_some(),
        "json_valid": parsed.is_some(),
        "output": parsed,
        "report": report,
        "output_chars": body.chars().count(),
    });
    if let Some(p) = &parsed {
        if task == "C01" {
            if p["format"] == "text" {
                out["rendered"] = json!({"kind": "Text prompt", "text": p["prompt"]});
            } else if input["target"]["family"] == "minimax-h3" || p.get("detailed_description").is_some() {
                match cinema_ir::h3::render(p) {
                    Ok(t) => out["rendered"] = json!({"kind": "Six-section H3 text", "text": t}),
                    Err(e) => out["rendered"] = json!({"kind": "Six-section H3 text", "error": e}),
                }
            } else if p.get("prompt").is_some() {
                out["rendered"] = json!({"kind": "Prompt", "text": p["prompt"], "negative": p.get("negative_prompt")});
            }
        }
        if task == "C11" {
            out["resolved"] = cinema_ir::compile::resolve_selection(p, &input["need"], reg);
        }
    }
    out
}

fn record(ctx: &Ctx, id: &str, req: &Value, status: &str, err: Option<&str>) {
    let (done, chk, gpu, t_start, t_first) = {
        let live = LIVE.lock().unwrap();
        let Some(l) = live.get(id) else { return };
        let done = l.events.iter().rev().find(|e| e["event"] == "done").cloned().unwrap_or(json!({}));
        let chk = l.events.iter().rev().find(|e| e["event"] == "check").cloned().unwrap_or(json!({}));
        let gpu = l.events.iter().rev().find_map(|e| e["gpu"].as_i64());
        (done, chk, gpu, l.t_start, l.t_first)
    };
    let errors = chk["report"]["errors"].as_array().map(|a| a.len() as i64);
    let warnings = chk["report"]["warnings"].as_array().map(|a| a.len() as i64);
    let b = |v: &Value| v.as_bool().map(|x| x as i64);
    let request = json!({"model": req["model"], "task": req["task"], "input": req["input"], "max_new_tokens": req["max_new_tokens"], "generation": req["generation"], "source": req["source"]});
    ctx.with_db(|c| {
        c.execute(
            "INSERT OR REPLACE INTO tests(id, created, model, task, status, gpu, t_start, t_first, t_end, prompt_tokens, completion_tokens, ttft, decode_tps, prefill_tps, seconds, finish, json_strict, json_valid, validator_ok, errors, warnings, request, output, check_json, error)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20, ?21, ?22, ?23, ?24, ?25)",
            params![
                id, db::now(), req["model"].as_str().unwrap_or(""), req["task"].as_str().unwrap_or(""), status, gpu,
                t_start, t_first, epoch(), done["prompt_tokens"].as_i64(), done["completion_tokens"].as_i64(),
                done["ttft"].as_f64(), done["decode_tps"].as_f64(), done["prefill_tps"].as_f64(), done["seconds"].as_f64(),
                done["finish"].as_str(), b(&chk["json_strict"]), b(&chk["json_valid"]), b(&chk["report"]["ok"]), errors, warnings,
                request.to_string(), done["text"].as_str(), chk.to_string(), err,
            ],
        )?;
        Ok(())
    });
}

/// Events of a test after `since`; a test no longer in memory comes from the table.
pub fn events(ctx: &Ctx, id: &str, since: usize) -> Result<Value> {
    if let Some(l) = LIVE.lock().unwrap().get(id) {
        let ev: Vec<Value> = l.events.iter().skip(since).cloned().collect();
        return Ok(json!({"id": id, "events": ev, "next": l.events.len(), "finished": l.finished}));
    }
    let rec = ctx.try_db(|c| {
        c.query_row("SELECT request, output, check_json, status, error, prompt_tokens, completion_tokens, ttft, decode_tps, prefill_tps, seconds, finish, gpu FROM tests WHERE id = ?1", [id], |r| {
            let j = |s: Option<String>| s.and_then(|s| serde_json::from_str::<Value>(&s).ok()).unwrap_or(Value::Null);
            Ok(json!({
                "request": j(r.get(0)?), "text": r.get::<_, Option<String>>(1)?, "check": j(r.get(2)?), "status": r.get::<_, String>(3)?, "error": r.get::<_, Option<String>>(4)?,
                "prompt_tokens": r.get::<_, Option<i64>>(5)?, "completion_tokens": r.get::<_, Option<i64>>(6)?, "ttft": r.get::<_, Option<f64>>(7)?,
                "decode_tps": r.get::<_, Option<f64>>(8)?, "prefill_tps": r.get::<_, Option<f64>>(9)?, "seconds": r.get::<_, Option<f64>>(10)?,
                "finish": r.get::<_, Option<String>>(11)?, "gpu": r.get::<_, Option<i64>>(12)?,
            }))
        })
        .map_err(anyhow::Error::from)
    })
    .map_err(|_| anyhow!("test {id} not found"))?;
    Ok(json!({"id": id, "events": [], "next": 0, "finished": true, "record": rec}))
}

/// Recent tests and per-minute token throughput (completion tokens spread
/// over their decoding interval, prompt tokens over prefill).
pub fn history(ctx: &Ctx, minutes: u64) -> Result<Value> {
    let minutes = minutes.clamp(10, 1440);
    let now = epoch();
    let from = (now / 60.0).floor() * 60.0 - (minutes as f64 - 1.0) * 60.0;
    let rows: Vec<Value> = ctx.try_db(|c| {
        let mut st = c.prepare("SELECT id, created, model, task, status, gpu, prompt_tokens, completion_tokens, ttft, decode_tps, prefill_tps, seconds, finish, json_strict, json_valid, validator_ok, errors, warnings, t_start, t_first, t_end FROM tests ORDER BY t_start DESC LIMIT 300")?;
        let v = st
            .query_map([], |r| {
                Ok(json!({
                    "id": r.get::<_, String>(0)?, "created": r.get::<_, String>(1)?, "model": r.get::<_, String>(2)?, "task": r.get::<_, String>(3)?,
                    "status": r.get::<_, String>(4)?, "gpu": r.get::<_, Option<i64>>(5)?, "prompt_tokens": r.get::<_, Option<i64>>(6)?,
                    "completion_tokens": r.get::<_, Option<i64>>(7)?, "ttft": r.get::<_, Option<f64>>(8)?, "decode_tps": r.get::<_, Option<f64>>(9)?,
                    "prefill_tps": r.get::<_, Option<f64>>(10)?, "seconds": r.get::<_, Option<f64>>(11)?, "finish": r.get::<_, Option<String>>(12)?,
                    "json_strict": r.get::<_, Option<i64>>(13)?, "json_valid": r.get::<_, Option<i64>>(14)?, "validator_ok": r.get::<_, Option<i64>>(15)?,
                    "errors": r.get::<_, Option<i64>>(16)?, "warnings": r.get::<_, Option<i64>>(17)?,
                    "t_start": r.get::<_, Option<f64>>(18)?, "t_first": r.get::<_, Option<f64>>(19)?, "t_end": r.get::<_, Option<f64>>(20)?,
                }))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(v)
    })?;
    // Intervals: (prefill start, first token, end, prompt tokens, completion tokens).
    let mut spans: Vec<(f64, f64, f64, f64, f64)> = rows
        .iter()
        .filter_map(|r| {
            let s = r["t_start"].as_f64()?;
            let e = r["t_end"].as_f64()?;
            let f = r["t_first"].as_f64().unwrap_or(e);
            Some((s, f, e, r["prompt_tokens"].as_f64().unwrap_or(0.0), r["completion_tokens"].as_f64().unwrap_or(0.0)))
        })
        .collect();
    for l in LIVE.lock().unwrap().values().filter(|l| !l.finished) {
        let f = l.t_first.unwrap_or(now);
        spans.push((l.t_start, f, now, l.prompt_tokens as f64, l.tokens as f64));
    }
    let overlap = |a: f64, b: f64, x: f64, y: f64| (b.min(y) - a.max(x)).max(0.0);
    let spread = |a: f64, b: f64, n: f64, x: f64, y: f64| if b > a { n * overlap(a, b, x, y) / (b - a) } else if a >= x && a < y { n } else { 0.0 };
    let mut t = vec![];
    let (mut out, mut inp, mut req) = (vec![], vec![], vec![]);
    for i in 0..minutes {
        let x = from + i as f64 * 60.0;
        let y = x + 60.0;
        t.push(x);
        out.push(spans.iter().map(|s| spread(s.1, s.2, s.4, x, y)).sum::<f64>().round());
        inp.push(spans.iter().map(|s| spread(s.0, s.1, s.3, x, y)).sum::<f64>().round());
        req.push(spans.iter().filter(|s| s.0 >= x && s.0 < y).count() as f64);
    }
    let (x, y) = (now - 60.0, now);
    let last = json!({
        "out": spans.iter().map(|s| spread(s.1, s.2, s.4, x, y)).sum::<f64>().round(),
        "inp": spans.iter().map(|s| spread(s.0, s.1, s.3, x, y)).sum::<f64>().round(),
        "req": spans.iter().filter(|s| s.0 >= x).count(),
    });
    let recent: Vec<Value> = rows.into_iter().take(50).collect();
    Ok(json!({"rows": recent, "series": {"t": t, "out": out, "inp": inp, "req": req}, "last_minute": last, "now": now}))
}

/// Held-out samples of a dataset for the sample picker (cached per dataset).
pub async fn samples(ctx: &Ctx, dataset: &str, task: Option<&str>, generator: Option<&str>, level: Option<&str>, index: usize) -> Result<Value> {
    let d = ctx.try_db(|c| db::dataset(c, dataset))?.ok_or_else(|| anyhow!("dataset {dataset} not found"))?;
    let cache = EVAL_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    let hit = cache.lock().unwrap().get(dataset).cloned();
    let all = match hit {
        Some(a) => a,
        None => {
            let path = std::path::Path::new(&d.dir).join("samples.jsonl");
            let v = tokio::task::spawn_blocking(move || -> Vec<Value> {
                let s = std::fs::read_to_string(path).unwrap_or_default();
                s.lines()
                    .filter(|l| l.contains("\"eval\""))
                    .filter_map(|l| serde_json::from_str::<Value>(l).ok())
                    .filter(|v| v["split"] == "eval")
                    .map(|v| json!({"id": v["id"], "task": v["task"], "generator": v["generator"], "level": v["level"], "input": v["input"], "output": v["output"]}))
                    .collect()
            })
            .await?;
            let a = Arc::new(v);
            let mut c = cache.lock().unwrap();
            if c.len() > 4 {
                c.clear();
            }
            c.insert(dataset.to_string(), a.clone());
            a
        }
    };
    let pick: Vec<&Value> = all
        .iter()
        .filter(|v| task.map(|t| v["task"] == t).unwrap_or(true))
        .filter(|v| generator.map(|g| v["generator"] == g).unwrap_or(true))
        .filter(|v| level.map(|l| v["level"] == l).unwrap_or(true))
        .collect();
    let mut gens: BTreeMap<String, usize> = BTreeMap::new();
    for v in all.iter().filter(|v| task.map(|t| v["task"] == t).unwrap_or(true)) {
        *gens.entry(v["generator"].as_str().unwrap_or("").to_string()).or_default() += 1;
    }
    let i = if pick.is_empty() { 0 } else { index % pick.len() };
    Ok(json!({"total": pick.len(), "index": i, "sample": pick.get(i), "generators": gens}))
}
