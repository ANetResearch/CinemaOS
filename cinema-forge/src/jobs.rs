//! Job engine: dataset builds run in-process; training and evaluation run as
//! child processes in their own process group, whose id is recorded so that
//! cancellation signals only that group.

use crate::builder::{self, BuildParams};
use crate::db::{self, new_id, now, Dataset, Eval};
use crate::gpu;
use crate::state::Ctx;
use anyhow::{anyhow, Result};
use cinema_ir::validate::validate;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

fn flag(ctx: &Ctx, id: &str) -> Arc<AtomicBool> {
    let f = Arc::new(AtomicBool::new(false));
    ctx.cancels.lock().unwrap().insert(id.to_string(), f.clone());
    f
}

fn finish(ctx: &Ctx, id: &str, res: &Result<()>, cancel: &AtomicBool) {
    let (st, err) = match res {
        Ok(()) => ("succeeded", None),
        Err(_) if cancel.load(Ordering::Relaxed) => ("cancelled", None),
        Err(e) => ("failed", Some(e.to_string())),
    };
    ctx.with_db(|c| db::set_status(c, id, st, err.as_deref()));
    ctx.cancels.lock().unwrap().remove(id);
}

// ---------------------------------------------------------------- dataset

pub fn start_dataset(ctx: Arc<Ctx>, p: BuildParams) -> Result<(String, String)> {
    let ds_id = new_id("ds");
    let job_id = new_id("job");
    let dir = ctx.cfg.dir("datasets").join(&ds_id);
    let params = json!({"dataset_id": ds_id, "build": p});
    ctx.try_db(|c| {
        db::insert_job(c, &job_id, "dataset_build", &p.name, &params, &dir.display().to_string())?;
        db::upsert_dataset(c, &Dataset { id: ds_id.clone(), name: p.name.clone(), created: now(), job_id: Some(job_id.clone()), status: "building".into(), stats: json!({}), dir: dir.display().to_string() })
    })?;
    spawn_dataset(ctx, job_id.clone(), ds_id.clone(), p);
    Ok((job_id, ds_id))
}

fn spawn_dataset(ctx: Arc<Ctx>, job_id: String, ds_id: String, p: BuildParams) {
    let cancel = flag(&ctx, &job_id);
    tokio::spawn(async move {
        ctx.with_db(|c| db::set_status(c, &job_id, "running", None));
        let r = builder::run(ctx.clone(), job_id.clone(), ds_id.clone(), p.clone(), cancel.clone()).await;
        let dir = ctx.cfg.dir("datasets").join(&ds_id);
        let stats = builder::summarize(&dir).unwrap_or(json!({}));
        let status = if r.is_ok() { "ready" } else { "partial" };
        ctx.with_db(|c| {
            db::upsert_dataset(c, &Dataset { id: ds_id.clone(), name: p.name.clone(), created: String::new(), job_id: Some(job_id.clone()), status: status.into(), stats: stats.clone(), dir: dir.display().to_string() })
        });
        finish(&ctx, &job_id, &r.map(|_| ()), &cancel);
    });
}

pub fn resume(ctx: Arc<Ctx>, id: &str) -> Result<()> {
    let j = ctx.try_db(|c| db::job(c, id))?.ok_or_else(|| anyhow!("job not found"))?;
    if j.kind != "dataset_build" {
        return Err(anyhow!("only dataset builds can be resumed"));
    }
    if j.status == "running" || ctx.cancels.lock().unwrap().contains_key(id) {
        return Err(anyhow!("job is running"));
    }
    let ds_id = j.params["dataset_id"].as_str().unwrap_or("").to_string();
    let p: BuildParams = serde_json::from_value(j.params["build"].clone())?;
    ctx.with_db(|c| {
        c.execute("UPDATE jobs SET status='queued', finished=NULL, error=NULL WHERE id=?", [id])?;
        c.execute("UPDATE datasets SET status='building' WHERE id=?", [&ds_id])?;
        Ok(())
    });
    spawn_dataset(ctx, id.to_string(), ds_id, p);
    Ok(())
}

// ---------------------------------------------------------------- registry

pub fn start_registry(ctx: Arc<Ctx>) -> Result<String> {
    let job_id = new_id("job");
    ctx.try_db(|c| db::insert_job(c, &job_id, "registry_build", "registry", &json!({}), &ctx.cfg.data_dir.display().to_string()))?;
    let cancel = flag(&ctx, &job_id);
    let id = job_id.clone();
    tokio::spawn(async move {
        ctx.with_db(|c| db::set_status(c, &id, "running", None));
        let c2 = ctx.clone();
        let r = tokio::task::spawn_blocking(move || -> Result<Value> {
            let (reg, stats) = crate::registry_build::build(&c2.cfg.data_dir, &c2.cfg.repo_dir)?;
            let tmp = c2.cfg.data_dir.join("registry.json.tmp");
            std::fs::write(&tmp, serde_json::to_vec(&reg)?)?;
            std::fs::rename(&tmp, c2.cfg.data_dir.join("registry.json"))?;
            c2.set_registry(reg);
            Ok(stats)
        })
        .await
        .map_err(|e| anyhow!("{e}"))
        .and_then(|x| x);
        let r = match r {
            Ok(stats) => {
                ctx.with_db(|c| db::set_progress(c, &id, &stats));
                Ok(())
            }
            Err(e) => Err(e),
        };
        finish(&ctx, &id, &r, &cancel);
    });
    Ok(job_id)
}

// ---------------------------------------------------------------- training

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TrainParams {
    pub name: String,
    pub dataset_id: String,
    #[serde(default)]
    pub base_model: Option<String>,
    #[serde(default = "d4")]
    pub gpus: usize,
    #[serde(default = "d1")]
    pub min_gpus: usize,
    #[serde(default = "d_epochs")]
    pub epochs: f64,
    #[serde(default = "d_lr")]
    pub lr: f64,
    #[serde(default = "d_r")]
    pub lora_r: u32,
    #[serde(default = "d_alpha")]
    pub lora_alpha: u32,
    #[serde(default = "d_dropout")]
    pub lora_dropout: f64,
    #[serde(default = "d_maxlen")]
    pub max_len: usize,
    #[serde(default = "d_batch")]
    pub global_batch: usize,
    /// Padded tokens per micro-batch (one sample longer than this forms its own micro-batch).
    #[serde(default = "d_micro")]
    pub micro_tokens: usize,
    #[serde(default = "d_warmup")]
    pub warmup_ratio: f64,
    #[serde(default = "d_eval_every")]
    pub eval_every: usize,
    #[serde(default = "d_seed")]
    pub seed: u64,
}
fn d4() -> usize { 4 }
fn d1() -> usize { 1 }
fn d_epochs() -> f64 { 2.0 }
fn d_lr() -> f64 { 1e-4 }
fn d_r() -> u32 { 64 }
fn d_alpha() -> u32 { 128 }
fn d_dropout() -> f64 { 0.05 }
fn d_maxlen() -> usize { 20480 }
fn d_micro() -> usize { 24576 }
fn d_batch() -> usize { 32 }
fn d_warmup() -> f64 { 0.03 }
fn d_eval_every() -> usize { 100 }
fn d_seed() -> u64 { 42 }

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EvalParams {
    pub name: String,
    pub dataset_id: String,
    /// Models to compare: "base" or a training job id (its final adapter).
    pub models: Vec<String>,
    #[serde(default = "d_per_task")]
    pub per_task: usize,
    /// Prompts per task (keys C01 … C12, "*" for the rest); overrides per_task.
    /// C01 counts are spread evenly over its generator and level strata.
    #[serde(default)]
    pub counts: Option<BTreeMap<String, usize>>,
    #[serde(default = "d_new_tokens")]
    pub max_new_tokens: usize,
    /// Padded tokens (prompt + max_new_tokens) per generation batch.
    #[serde(default = "d_batch_tokens")]
    pub batch_tokens: usize,
    /// Decoding options passed to generation: do_sample, temperature, top_p, top_k,
    /// repetition_penalty, seed. Default: greedy decoding.
    #[serde(default)]
    pub generation: Option<Value>,
    #[serde(default = "d1")]
    pub gpus: usize,
    /// Where the answers come from: "http" ([inference] in forge.toml) or "local" (generate.py on
    /// `gpus` cards). Default: "http" when a server is configured.
    #[serde(default)]
    pub backend: Option<String>,
    /// Decoding: "production" (HTTP only, the default there) gives each task its own output cap and
    /// asks once more with a repetition penalty when an answer reaches it (`cinema_ir::decode`);
    /// "fixed" asks once with `max_new_tokens` for every prompt, as the local backend always does.
    #[serde(default)]
    pub policy: Option<String>,
    /// Reuse the exact prompts of an earlier evaluation (its id) instead of selecting them from
    /// the dataset, so results stay comparable when a dataset gains held-out samples.
    #[serde(default)]
    pub prompts_from: Option<String>,
}
fn d_per_task() -> usize { 24 }
fn d_new_tokens() -> usize { 12288 }
fn d_batch_tokens() -> usize { 196608 }

fn reserved(ctx: &Ctx) -> Vec<(u32, String)> {
    let jobs = ctx.with_db(|c| db::jobs(c, None, 500)).unwrap_or_default();
    jobs.into_iter()
        .filter(|j| j.status == "running" || j.status == "starting")
        .filter_map(|j| j.gpus.map(|g| (g, j.id)))
        .flat_map(|(g, id)| g.split(',').filter_map(|x| x.trim().parse().ok()).map(|i| (i, id.clone())).collect::<Vec<_>>())
        .collect()
}

fn dataset_dir(ctx: &Ctx, id: &str) -> Result<PathBuf> {
    let d = ctx.try_db(|c| db::dataset(c, id))?.ok_or_else(|| anyhow!("dataset {id} not found"))?;
    Ok(PathBuf::from(d.dir))
}

pub fn start_train(ctx: Arc<Ctx>, p: TrainParams) -> Result<String> {
    let ds = dataset_dir(&ctx, &p.dataset_id)?;
    let job_id = new_id("run");
    let out = ctx.cfg.dir("runs").join(&job_id);
    std::fs::create_dir_all(&out)?;
    let base = p.base_model.clone().unwrap_or(ctx.cfg.base_model.display().to_string());
    let cfg = json!({
        "base_model": base,
        "data": ds.join("samples.jsonl"),
        "out_dir": out,
        "epochs": p.epochs, "lr": p.lr, "lora_r": p.lora_r, "lora_alpha": p.lora_alpha, "lora_dropout": p.lora_dropout,
        "max_len": p.max_len, "micro_tokens": p.micro_tokens, "global_batch": p.global_batch, "warmup_ratio": p.warmup_ratio, "eval_every": p.eval_every, "seed": p.seed,
    });
    std::fs::write(out.join("train.json"), serde_json::to_vec_pretty(&cfg)?)?;
    ctx.try_db(|c| db::insert_job(c, &job_id, "train", &p.name, &serde_json::to_value(&p)?, &out.display().to_string()))?;
    let script = ctx.cfg.repo_dir.join("cinema-model/training/sft.py");
    let args = vec![script.display().to_string(), "--config".into(), out.join("train.json").display().to_string()];
    spawn_child(ctx, job_id.clone(), out, args, p.gpus, p.min_gpus, None);
    Ok(job_id)
}

pub fn start_eval(ctx: Arc<Ctx>, mut p: EvalParams) -> Result<String> {
    let configured = !ctx.cfg.inference.base_url.is_empty();
    let http = match p.backend.as_deref() {
        None => configured,
        Some("http") if configured => true,
        Some("http") => return Err(anyhow!("no inference server is configured ([inference].base_url)")),
        Some("local") => false,
        Some(b) => return Err(anyhow!("unknown backend {b}: http or local")),
    };
    p.backend = Some(if http { "http" } else { "local" }.into());
    p.policy = Some(match (p.policy.as_deref(), http) {
        (None | Some("production"), true) => "production".into(),
        (None | Some("fixed"), _) => "fixed".into(),
        (Some("production"), false) => return Err(anyhow!("the production policy needs the http backend")),
        (Some(x), _) => return Err(anyhow!("unknown policy {x}: production or fixed")),
    });
    let ds = dataset_dir(&ctx, &p.dataset_id)?;
    let job_id = new_id("eval");
    let out = ctx.cfg.dir("evals").join(&job_id);
    std::fs::create_dir_all(&out)?;
    // Stratified held-out selection: up to per_task samples per generator.
    let mut by: BTreeMap<String, Vec<Value>> = BTreeMap::new();
    for line in std::fs::read_to_string(ds.join("samples.jsonl"))?.lines() {
        let Ok(v) = serde_json::from_str::<Value>(line) else { continue };
        if v["split"] != "eval" {
            continue;
        }
        let key = format!("{}:{}", v["generator"].as_str().unwrap_or(""), if v["task"] == "C01" { v["level"].as_str().unwrap_or("") } else { "" });
        by.entry(key).or_default().push(v);
    }
    let mut picked = vec![];
    let strata_of = |task: &str| by.values().filter(|v| v.first().map(|x| x["task"] == task).unwrap_or(false)).count().max(1);
    let mut per_key = BTreeMap::new();
    for (k, v) in &by {
        let task = v.first().and_then(|x| x["task"].as_str()).unwrap_or("").to_string();
        let per = match &p.counts {
            Some(c) => {
                let n = c.get(&task).or_else(|| c.get("*")).copied().unwrap_or(p.per_task);
                if task == "C01" { n.div_ceil(strata_of("C01")) } else { n }
            }
            None if task == "C01" => (p.per_task / 4).max(4),
            None => p.per_task,
        };
        per_key.insert(k.clone(), per);
    }
    for (k, mut v) in by {
        v.sort_by(|a, b| a["id"].as_str().cmp(&b["id"].as_str()));
        picked.extend(v.into_iter().take(per_key[&k]));
    }
    let mut f = String::new();
    for v in &picked {
        f.push_str(&json!({"id": v["id"], "messages": [v["messages"][0], v["messages"][1]]}).to_string());
        f.push('\n');
    }
    if let Some(src) = &p.prompts_from {
        if !src.starts_with("eval-") || src.contains('/') || src.contains("..") {
            return Err(anyhow!("prompts_from must be an evaluation id"));
        }
        f = std::fs::read_to_string(ctx.cfg.dir("evals").join(src).join("prompts.jsonl")).map_err(|e| anyhow!("prompts_from {src}: {e}"))?;
    }
    std::fs::write(out.join("prompts.jsonl"), f)?;
    let mut models = vec![];
    for m in &p.models {
        if m == "base" {
            models.push(json!({"name": "base", "adapter": null}));
        } else {
            let j = ctx.try_db(|c| db::job(c, m))?.ok_or_else(|| anyhow!("run {m} not found"))?;
            let ad = PathBuf::from(j.out_dir.unwrap_or_default()).join("adapter");
            if !ad.join("adapter_config.json").exists() {
                return Err(anyhow!("run {m} has no final adapter"));
            }
            models.push(json!({"name": m, "adapter": ad}));
        }
    }
    let cfg = json!({
        "base_model": ctx.cfg.base_model, "prompts": out.join("prompts.jsonl"), "out_dir": out,
        "models": models, "max_new_tokens": p.max_new_tokens, "batch_tokens": p.batch_tokens, "generation": p.generation,
        "policy": p.policy,
    });
    std::fs::write(out.join("eval.json"), serde_json::to_vec_pretty(&cfg)?)?;
    ctx.try_db(|c| db::insert_job(c, &job_id, "eval", &p.name, &serde_json::to_value(&p)?, &out.display().to_string()))?;
    if http {
        spawn_http_eval(ctx, job_id.clone(), out, p.dataset_id);
        return Ok(job_id);
    }
    let script = ctx.cfg.repo_dir.join("cinema-model/training/generate.py");
    let args = vec![script.display().to_string(), "--config".into(), out.join("eval.json").display().to_string()];
    let ds_id = p.dataset_id.clone();
    spawn_child(ctx, job_id.clone(), out, args, p.gpus, 1, Some(ds_id));
    Ok(job_id)
}

/// An evaluation answered by the inference server; it runs inside the service and uses no card.
fn spawn_http_eval(ctx: Arc<Ctx>, id: String, out: PathBuf, ds: String) {
    let cancel = flag(&ctx, &id);
    tokio::spawn(async move {
        ctx.with_db(|c| db::set_status(c, &id, "running", None));
        let key = ctx.cfg.secrets().ok().and_then(|s| s.get("INFERENCE_API_KEY").cloned());
        let r = crate::infer::run(&ctx.cfg.inference, key, &out, cancel.clone(), || update_metrics(&ctx, &id, &out)).await;
        update_metrics(&ctx, &id, &out);
        let r = r.and_then(|()| score_eval(&ctx, &id, &ds, &out));
        finish(&ctx, &id, &r, &cancel);
    });
}

fn spawn_child(ctx: Arc<Ctx>, id: String, out: PathBuf, args: Vec<String>, want: usize, min: usize, eval_ds: Option<String>) {
    let cancel = flag(&ctx, &id);
    tokio::spawn(async move {
        let r = run_child(&ctx, &id, &out, &args, want, min, &cancel).await;
        let r = match (r, eval_ds) {
            (Ok(()), Some(ds)) => score_eval(&ctx, &id, &ds, &out),
            (r, _) => r,
        };
        finish(&ctx, &id, &r, &cancel);
    });
}

async fn run_child(ctx: &Arc<Ctx>, id: &str, out: &Path, args: &[String], want: usize, min: usize, cancel: &AtomicBool) -> Result<()> {
    // Wait for eligible cards; never displace anything.
    let (sel, cap) = loop {
        if cancel.load(Ordering::Relaxed) {
            return Err(anyhow!("cancelled"));
        }
        let g = gpu::query(&ctx.cfg.gpu, &reserved(ctx)).await;
        if let Some(sel) = gpu::pick(&g, want, min) {
            let cap = gpu::mem_cap_gib(&g, &sel, &ctx.cfg.gpu);
            break (sel, cap);
        }
        ctx.with_db(|c| {
            db::set_status(c, id, "waiting", None)?;
            db::set_progress(c, id, &json!({"waiting": "no eligible GPU", "checked": now()}))
        });
        tokio::time::sleep(Duration::from_secs(30)).await;
    };
    let gpus = sel.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(",");
    let exit_file = out.join("exit_code");
    let _ = std::fs::remove_file(&exit_file);
    let log = std::fs::OpenOptions::new().create(true).append(true).open(out.join("log.txt"))?;
    let mut cmd = tokio::process::Command::new("sh");
    cmd.arg("-c").arg("\"$@\"; echo $? > \"$0\"").arg(&exit_file);
    if sel.len() > 1 {
        cmd.arg(&ctx.cfg.python).args(["-m", "torch.distributed.run", "--standalone", "--nproc_per_node", &sel.len().to_string()]);
    } else {
        cmd.arg(&ctx.cfg.python);
    }
    cmd.args(args)
        .env("CUDA_VISIBLE_DEVICES", &gpus)
        .env("FORGE_MEM_CAP_GIB", format!("{cap:.1}"))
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
    let pgid = child.id().map(|x| x as i64);
    ctx.with_db(|c| {
        db::set_proc(c, id, pgid, Some(&gpus))?;
        db::set_status(c, id, "running", None)?;
        db::set_progress(c, id, &json!({"gpus": gpus, "mem_cap_gib": cap}))
    });
    tracing::info!("job {id}: started pgid {:?} on GPUs {gpus} (cap {cap:.1} GiB)", pgid);
    drop(child);
    monitor(ctx, id, out, pgid.unwrap_or(0), cancel).await
}

fn alive(pgid: i64) -> bool {
    pgid > 0 && unsafe { libc::kill(-(pgid as i32), 0) } == 0
}

pub fn signal_group(pgid: i64, sig: i32) {
    if pgid > 1 {
        unsafe {
            libc::kill(-(pgid as i32), sig);
        }
    }
}

async fn monitor(ctx: &Arc<Ctx>, id: &str, out: &Path, pgid: i64, cancel: &AtomicBool) -> Result<()> {
    let exit_file = out.join("exit_code");
    let mut sent_term: Option<std::time::Instant> = None;
    let mut tick = 0u64;
    loop {
        if let Ok(s) = std::fs::read_to_string(&exit_file) {
            // Let the group finish writing before reading results.
            for _ in 0..30 {
                if !alive(pgid) {
                    break;
                }
                tokio::time::sleep(Duration::from_secs(1)).await;
            }
            update_metrics(ctx, id, out);
            let code: i32 = s.trim().parse().unwrap_or(-1);
            if cancel.load(Ordering::Relaxed) {
                return Err(anyhow!("cancelled"));
            }
            return if code == 0 { Ok(()) } else { Err(anyhow!("process exited with code {code}; see log")) };
        }
        if !alive(pgid) && !exit_file.exists() {
            tokio::time::sleep(Duration::from_secs(2)).await;
            if !exit_file.exists() {
                return Err(anyhow!("process group {pgid} ended without an exit code"));
            }
            continue;
        }
        if cancel.load(Ordering::Relaxed) {
            match sent_term {
                None => {
                    signal_group(pgid, libc::SIGTERM);
                    sent_term = Some(std::time::Instant::now());
                }
                Some(t) if t.elapsed().as_secs() > 60 => signal_group(pgid, libc::SIGKILL),
                _ => {}
            }
        }
        if tick % 6 == 0 {
            update_metrics(ctx, id, out);
        }
        tick += 1;
        tokio::time::sleep(Duration::from_secs(5)).await;
    }
}

fn update_metrics(ctx: &Ctx, id: &str, out: &Path) {
    let Ok(s) = std::fs::read_to_string(out.join("metrics.jsonl")) else { return };
    let mut last_train = Value::Null;
    let mut last_eval = Value::Null;
    let mut info = Value::Null;
    for l in s.lines() {
        if let Ok(v) = serde_json::from_str::<Value>(l) {
            match v["kind"].as_str() {
                Some("train") => last_train = v,
                Some("eval") => last_eval = v,
                Some("info") => info = v,
                _ => {}
            }
        }
    }
    let job = ctx.with_db(|c| db::job(c, id)).flatten();
    let mut p = job.map(|j| j.progress).unwrap_or(json!({}));
    if !p.is_object() {
        p = json!({});
    }
    p["train"] = last_train;
    p["eval"] = last_eval;
    if !info.is_null() {
        p["info"] = info;
    }
    ctx.with_db(|c| db::set_progress(c, id, &p));
}

pub fn cancel(ctx: &Ctx, id: &str) -> Result<()> {
    let j = ctx.try_db(|c| db::job(c, id))?.ok_or_else(|| anyhow!("job not found"))?;
    if let Some(f) = ctx.cancels.lock().unwrap().get(id) {
        f.store(true, Ordering::Relaxed);
        return Ok(());
    }
    // Orphaned child from an earlier service instance.
    if let Some(pg) = j.pgid {
        if alive(pg) {
            signal_group(pg, libc::SIGTERM);
        }
    }
    ctx.with_db(|c| db::set_status(c, id, "cancelled", None));
    Ok(())
}

/// Called at start-up: resume dataset builds; re-attach to live child groups.
pub fn recover(ctx: Arc<Ctx>) {
    let jobs = ctx.with_db(|c| db::jobs(c, None, 1000)).unwrap_or_default();
    for j in jobs {
        if !matches!(j.status.as_str(), "running" | "queued" | "waiting" | "starting") {
            continue;
        }
        match j.kind.as_str() {
            "dataset_build" => {
                tracing::info!("resuming dataset build {}", j.id);
                let _ = ctx.with_db(|c| db::set_status(c, &j.id, "interrupted", None));
                let _ = resume(ctx.clone(), &j.id);
            }
            "train" | "eval" if j.pgid.is_some() && j.status == "running" => {
                let pg = j.pgid.unwrap();
                let out = PathBuf::from(j.out_dir.clone().unwrap_or_default());
                let cancel = flag(&ctx, &j.id);
                let ctx2 = ctx.clone();
                let id = j.id.clone();
                let ds = if j.kind == "eval" { j.params["dataset_id"].as_str().map(String::from) } else { None };
                tracing::info!("re-attaching to {} (pgid {pg})", j.id);
                tokio::spawn(async move {
                    let r = monitor(&ctx2, &id, &out, pg, &cancel).await;
                    let r = match (r, ds) {
                        (Ok(()), Some(ds)) => score_eval(&ctx2, &id, &ds, &out),
                        (r, _) => r,
                    };
                    finish(&ctx2, &id, &r, &cancel);
                });
            }
            "eval" if j.params["backend"] == "http" => {
                tracing::info!("resuming evaluation {}", j.id);
                let out = PathBuf::from(j.out_dir.clone().unwrap_or_default());
                let ds = j.params["dataset_id"].as_str().unwrap_or("").to_string();
                spawn_http_eval(ctx.clone(), j.id.clone(), out, ds);
            }
            _ => {
                ctx.with_db(|c| db::set_status(c, &j.id, "failed", Some("interrupted by a service restart")));
            }
        }
    }
}

// ---------------------------------------------------------------- scoring

fn jaccard(a: &HashSet<String>, b: &HashSet<String>) -> f64 {
    if a.is_empty() && b.is_empty() {
        return 1.0;
    }
    a.intersection(b).count() as f64 / a.union(b).count() as f64
}

fn lora_ids(v: &Value) -> HashSet<String> {
    v.get("loras").and_then(Value::as_array).into_iter().flatten().filter_map(|l| l["id"].as_str().map(String::from)).collect()
}

/// Score generated outputs with the Cinema Validator and compare with the teacher.
/// Scores an evaluation. A panic in a validator or renderer fails the job instead of leaving it
/// running.
pub fn score_eval(ctx: &Ctx, id: &str, ds_id: &str, out: &Path) -> Result<()> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| score_eval_inner(ctx, id, ds_id, out))).unwrap_or_else(|p| {
        let why = p.downcast_ref::<String>().cloned().or_else(|| p.downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or_default();
        Err(anyhow!("scoring failed: {why}"))
    })
}

fn score_eval_inner(ctx: &Ctx, id: &str, ds_id: &str, out: &Path) -> Result<()> {
    let ds = dataset_dir(ctx, ds_id)?;
    let reg = ctx.registry();
    let mut refs: HashMap<String, Value> = HashMap::new();
    for l in std::fs::read_to_string(ds.join("samples.jsonl"))?.lines() {
        if let Ok(v) = serde_json::from_str::<Value>(l) {
            if v["split"] == "eval" {
                refs.insert(v["id"].as_str().unwrap_or("").to_string(), v);
            }
        }
    }
    #[derive(Default, Clone, Serialize)]
    struct Acc {
        n: u64,
        json_strict: u64,
        json_lenient: u64,
        valid: u64,
        errors: u64,
        c11_model_match: u64,
        c11_lora_jaccard: f64,
        c11_n: u64,
        gen_tokens: u64,
        seconds: f64,
        /// First answers that reached the cap (asked again under the production policy).
        first_at_cap: u64,
        /// Final answers that reached the cap.
        final_at_cap: u64,
    }
    let mut acc: BTreeMap<String, BTreeMap<String, Acc>> = BTreeMap::new();
    let mut detail = String::new();
    for l in std::fs::read_to_string(out.join("predictions.jsonl"))?.lines() {
        let Ok(p) = serde_json::from_str::<Value>(l) else { continue };
        let sid = p["id"].as_str().unwrap_or("");
        let Some(r) = refs.get(sid) else { continue };
        let task = r["task"].as_str().unwrap_or("");
        let model = p["model"].as_str().unwrap_or("?").to_string();
        let text = p["text"].as_str().unwrap_or("");
        let strict = serde_json::from_str::<Value>(text.trim()).ok().filter(Value::is_object);
        let lenient = strict.clone().or_else(|| crate::teacher::parse_json(text));
        let key = if task == "C01" { format!("C01/{}", r["generator"].as_str().unwrap_or("")) } else { task.to_string() };
        for k in [key.as_str(), "ALL"] {
            let a = acc.entry(model.clone()).or_default().entry(k.to_string()).or_default();
            a.n += 1;
            a.gen_tokens += p["tokens"].as_u64().unwrap_or(0);
            a.seconds += p["seconds"].as_f64().unwrap_or(0.0);
            let at_cap = p["finish"] == "length";
            a.first_at_cap += u64::from(at_cap || p["retried"] == true);
            a.final_at_cap += u64::from(at_cap);
            if strict.is_some() {
                a.json_strict += 1;
            }
        }
        let rep = lenient.as_ref().map(|o| validate(task, &r["input"], o, &reg));
        for k in [key.as_str(), "ALL"] {
            let a = acc.get_mut(&model).unwrap().get_mut(k).unwrap();
            if lenient.is_some() {
                a.json_lenient += 1;
            }
            if let Some(rep) = &rep {
                if rep.ok {
                    a.valid += 1;
                }
                a.errors += rep.errors.len() as u64;
            }
            if task == "C11" {
                if let Some(o) = &lenient {
                    a.c11_n += 1;
                    if o["base_model"] == r["output"]["base_model"] {
                        a.c11_model_match += 1;
                    }
                    a.c11_lora_jaccard += jaccard(&lora_ids(o), &lora_ids(&r["output"]));
                }
            }
        }
        detail.push_str(&json!({"id": sid, "model": model, "task": task, "json": lenient.is_some(), "report": rep}).to_string());
        detail.push('\n');
    }
    std::fs::write(out.join("scored.jsonl"), detail)?;
    let mut table = serde_json::Map::new();
    for (m, tasks) in &acc {
        let mut t = serde_json::Map::new();
        for (k, a) in tasks {
            let n = a.n.max(1) as f64;
            t.insert(k.clone(), json!({
                "n": a.n,
                "json_strict": a.json_strict as f64 / n,
                "json_valid": a.json_lenient as f64 / n,
                "validator_pass": a.valid as f64 / n,
                "errors_per_output": a.errors as f64 / n,
                "c11_model_match": if a.c11_n > 0 { Some(a.c11_model_match as f64 / a.c11_n as f64) } else { None },
                "c11_lora_jaccard": if a.c11_n > 0 { Some(a.c11_lora_jaccard / a.c11_n as f64) } else { None },
                "tokens_per_second": if a.seconds > 0.0 { a.gen_tokens as f64 / a.seconds } else { 0.0 },
                "first_at_cap": a.first_at_cap,
                "final_at_cap": a.final_at_cap,
            }));
        }
        table.insert(m.clone(), Value::Object(t));
    }
    let report = json!({"dataset_id": ds_id, "models": table});
    std::fs::write(out.join("report.json"), serde_json::to_vec_pretty(&report)?)?;
    ctx.try_db(|c| db::insert_eval(c, &Eval { id: id.to_string(), job_id: Some(id.to_string()), model: acc.keys().cloned().collect::<Vec<_>>().join(" vs "), dataset_id: ds_id.to_string(), created: now(), report: report.clone() }))?;
    Ok(())
}
