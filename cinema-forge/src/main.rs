//! cinema-forge: the Cinema-9B training console.

mod builder;
mod config;
mod db;
mod gpu;
mod infer;
mod jobs;
mod migrate;
mod modeltest;
mod registry_build;
mod state;
mod teacher;
mod web;

use anyhow::{anyhow, Result};
use clap::{Parser, Subcommand};
use sha2::{Digest, Sha256};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, RwLock};

#[derive(Parser)]
#[command(name = "cinema-forge", version, about = "Cinema-9B training console")]
struct Cli {
    #[arg(long, default_value = "forge.toml")]
    config: PathBuf,
    #[command(subcommand)]
    cmd: Option<Cmd>,
}

#[derive(Subcommand)]
enum Cmd {
    /// Run the web console and API (default).
    Serve,
    /// Scan the local model library for base models and write registry-src/models.tsv.
    Scan,
    /// Build the registry from the source snapshots and print statistics.
    Registry,
    /// Print the spec plan of a dataset build without calling the teacher.
    Plan {
        #[arg(long)]
        params: Option<PathBuf>,
    },
    /// Convert a dataset to the current task protocol and register it as a new dataset.
    Migrate {
        /// Source dataset id.
        #[arg(long)]
        from: String,
        /// Name of the new dataset.
        #[arg(long)]
        name: String,
        /// C01 families whose samples are dropped (repeatable).
        #[arg(long = "drop-c01-family")]
        drop_c01_family: Vec<String>,
    },
    /// Write the task text of each real-prompt spec (C01_real, C01_user) to <out>/<id>.md.
    Tasks {
        /// Spec list (JSON lines, as private/capture/real_specs.jsonl).
        #[arg(long)]
        specs: PathBuf,
        #[arg(long)]
        out: PathBuf,
    },
    /// Check offline demonstrations against their specs and, unless --check, register them as a
    /// new dataset.
    Import {
        #[arg(long)]
        specs: PathBuf,
        /// Answers, one JSON object per line: {"id", "answer", "judge"?}.
        #[arg(long)]
        answers: PathBuf,
        /// Name of the new dataset (ignored with --check).
        #[arg(long, default_value = "offline")]
        name: String,
        /// Who wrote the answers (recorded in each sample's meta.teacher).
        #[arg(long, default_value = "claude-opus (offline demonstrations)")]
        author: String,
        /// Only check: print each rejected answer and the counts, register nothing.
        #[arg(long)]
        check: bool,
    },
    /// Concatenate datasets (train and eval splits kept) into a new registered dataset.
    Merge {
        /// Source dataset ids (repeatable).
        #[arg(long = "from", required = true)]
        from: Vec<String>,
        /// Name of the new dataset.
        #[arg(long)]
        name: String,
        /// File of sample ids (one per line) to leave out.
        #[arg(long)]
        exclude: Option<PathBuf>,
    },
}

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt().with_env_filter(tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into())).init();
    let cli = Cli::parse();
    let cfg = config::Config::load(&cli.config)?;
    for d in ["datasets", "runs", "evals", "registry-src", "private"] {
        std::fs::create_dir_all(cfg.dir(d))?;
    }
    match cli.cmd.unwrap_or(Cmd::Serve) {
        Cmd::Scan => {
            let n = scan_models(&cfg)?;
            println!("{n} base model files written to registry-src/models.tsv");
            Ok(())
        }
        Cmd::Registry => {
            let (reg, stats) = registry_build::build(&cfg.data_dir, &cfg.repo_dir)?;
            std::fs::write(cfg.data_dir.join("registry.json"), serde_json::to_vec(&reg)?)?;
            println!("{}", serde_json::to_string_pretty(&stats)?);
            Ok(())
        }
        Cmd::Plan { params } => {
            let reg = state::load_registry(&cfg)?;
            let p: builder::BuildParams = match params {
                Some(p) => serde_json::from_str(&std::fs::read_to_string(p)?)?,
                None => builder::BuildParams { name: "plan".into(), quotas: builder::default_quotas(), effort: "high".into(), eval_percent: 3, eval_min: builder::default_eval_min(), seed: 20261225, max_tokens: 24000, real_source: None },
            };
            let mut specs = builder::plan_specs(&p, &std::fs::read_to_string(cfg.repo_dir.join("cinema-datasets/seeds.yaml"))?, &reg)?;
            specs.extend(builder::plan_real_specs(&p, &cfg.data_dir)?);
            let eval = specs.iter().filter(|s| s.split == "eval").count();
            println!("{} specs ({} eval)", specs.len(), eval);
            for s in specs.iter().take(5) {
                println!("{}", serde_json::to_string(s)?);
            }
            Ok(())
        }
        Cmd::Migrate { from, name, drop_c01_family } => {
            let reg = state::load_registry(&cfg)?;
            let conn = db::open(&cfg.data_dir.join("forge.sqlite"))?;
            let src = db::dataset(&conn, &from)?.ok_or_else(|| anyhow!("dataset {from} not found"))?;
            let id = format!("ds-{}-{}", chrono::Utc::now().format("%Y%m%d-%H%M%S"), &hex::encode(Sha256::digest(name.as_bytes()))[..4]);
            let to = cfg.dir("datasets").join(&id);
            let stats = migrate::run(std::path::Path::new(&src.dir), &to, &reg, &migrate::Options { drop_c01_families: drop_c01_family })?;
            db::upsert_dataset(
                &conn,
                &db::Dataset { id: id.clone(), name, created: db::now(), job_id: None, status: "ready".into(), stats: stats.clone(), dir: to.display().to_string() },
            )?;
            println!("{id}");
            println!("{}", serde_json::to_string_pretty(&stats["migrate"])?);
            Ok(())
        }
        Cmd::Tasks { specs, out } => {
            let reg = state::load_registry(&cfg)?;
            let specs = builder::load_real_specs(&specs)?;
            let n = builder::render_tasks(&reg, &cfg.repo_dir, &cfg.data_dir, &specs, &out)?;
            println!("{n} task texts written to {}", out.display());
            Ok(())
        }
        Cmd::Import { specs, answers, name, author, check } => {
            let reg = state::load_registry(&cfg)?;
            let specs = builder::load_real_specs(&specs)?;
            if check {
                let dir = std::env::temp_dir().join(format!("forge-check-{}", std::process::id()));
                let stats = builder::import_answers(&reg, &cfg.repo_dir, &cfg.data_dir, &specs, &answers, &dir, &author).await?;
                for line in std::fs::read_to_string(dir.join("rejects.jsonl")).unwrap_or_default().lines() {
                    let v: serde_json::Value = serde_json::from_str(line)?;
                    let why = v.get("report").map(|r| r["errors"].clone()).or_else(|| v.get("error").cloned()).or_else(|| v.get("assessment").cloned()).or_else(|| v.get("verdict").cloned()).unwrap_or_default();
                    println!("REJECT {} {} {}{}", v["id"].as_str().unwrap_or("?"), v["stage"].as_str().unwrap_or("?"), v["level"].as_str().map(|l| format!("[{l}] ")).unwrap_or_default(), why);
                }
                println!("{}", serde_json::to_string(&stats["build"])?);
                let _ = std::fs::remove_dir_all(&dir);
                return Ok(());
            }
            let conn = db::open(&cfg.data_dir.join("forge.sqlite"))?;
            let id = format!("ds-{}-{}", chrono::Utc::now().format("%Y%m%d-%H%M%S"), &hex::encode(Sha256::digest(name.as_bytes()))[..4]);
            let to = cfg.dir("datasets").join(&id);
            let stats = builder::import_answers(&reg, &cfg.repo_dir, &cfg.data_dir, &specs, &answers, &to, &author).await?;
            std::fs::write(to.join("params.json"), serde_json::to_vec_pretty(&serde_json::json!({"name": name, "offline": {"specs": specs.len(), "author": author}}))?)?;
            db::upsert_dataset(
                &conn,
                &db::Dataset { id: id.clone(), name, created: db::now(), job_id: None, status: "ready".into(), stats: stats.clone(), dir: to.display().to_string() },
            )?;
            println!("{id}");
            println!("{}", serde_json::to_string_pretty(&stats["build"])?);
            Ok(())
        }
        Cmd::Merge { from, name, exclude } => {
            let excluded: std::collections::HashSet<String> = match &exclude {
                Some(f) => std::fs::read_to_string(f)?.lines().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect(),
                None => Default::default(),
            };
            let conn = db::open(&cfg.data_dir.join("forge.sqlite"))?;
            let id = format!("ds-{}-{}", chrono::Utc::now().format("%Y%m%d-%H%M%S"), &hex::encode(Sha256::digest(name.as_bytes()))[..4]);
            let to = cfg.dir("datasets").join(&id);
            std::fs::create_dir_all(&to)?;
            let mut out = std::io::BufWriter::new(std::fs::File::create(to.join("samples.jsonl"))?);
            let mut seen = std::collections::HashSet::new();
            let mut sources = vec![];
            for f in &from {
                let src = db::dataset(&conn, f)?.ok_or_else(|| anyhow!("dataset {f} not found"))?;
                let (mut kept, mut dup, mut left_out) = (0u64, 0u64, 0u64);
                for line in std::fs::read_to_string(std::path::Path::new(&src.dir).join("samples.jsonl"))?.lines() {
                    let Ok(v) = serde_json::from_str::<serde_json::Value>(line) else { continue };
                    let sid = v["id"].as_str().unwrap_or("").to_string();
                    if excluded.contains(&sid) {
                        left_out += 1;
                        continue;
                    }
                    if !seen.insert(sid) {
                        dup += 1;
                        continue;
                    }
                    use std::io::Write as _;
                    writeln!(out, "{line}")?;
                    kept += 1;
                }
                sources.push(serde_json::json!({"dataset": f, "name": src.name, "samples": kept, "duplicates": dup, "excluded": left_out}));
            }
            drop(out);
            std::fs::write(to.join("params.json"), serde_json::to_vec_pretty(&serde_json::json!({"name": name, "merged_from": sources}))?)?;
            let mut stats = builder::summarize(&to)?;
            stats["merge"] = serde_json::json!(sources);
            db::upsert_dataset(
                &conn,
                &db::Dataset { id: id.clone(), name, created: db::now(), job_id: None, status: "ready".into(), stats: stats.clone(), dir: to.display().to_string() },
            )?;
            println!("{id}");
            println!("{}", serde_json::to_string_pretty(&stats["merge"])?);
            Ok(())
        }
        Cmd::Serve => serve(cfg).await,
    }
}

async fn serve(cfg: config::Config) -> Result<()> {
    let secrets = cfg.secrets()?;
    let access_key = secrets.get("FORGE_ACCESS_KEY").cloned().ok_or_else(|| anyhow!("FORGE_ACCESS_KEY missing in secrets file"))?;
    if access_key.len() < 16 {
        return Err(anyhow!("FORGE_ACCESS_KEY must have at least 16 characters"));
    }
    let session_token = hex::encode(Sha256::digest(format!("cinema-forge-session:{access_key}").as_bytes()));
    let teacher = match secrets.get("TEACHER_API_KEY") {
        Some(k) if !k.is_empty() => Some(teacher::Teacher::new(cfg.teacher.clone(), k.clone())?),
        _ => None,
    };
    let conn = db::open(&cfg.data_dir.join("forge.sqlite"))?;
    let reg = state::load_registry(&cfg)?;
    let listen = cfg.listen.clone();
    let ctx = Arc::new(state::Ctx {
        cfg,
        db: Mutex::new(conn),
        registry: RwLock::new(Arc::new(reg)),
        teacher,
        access_key,
        session_token,
        cancels: Mutex::new(Default::default()),
    });
    jobs::recover(ctx.clone());
    modeltest::recover(&ctx);
    let app = web::router(ctx);
    let lis = tokio::net::TcpListener::bind(&listen).await?;
    tracing::info!("cinema-forge listening on {listen}");
    axum::serve(lis, app).await?;
    Ok(())
}

/// Base-model files (weights only) under the library's model folders.
fn scan_models(cfg: &config::Config) -> Result<usize> {
    let mut rows = vec![];
    for sub in ["diffusion_models", "unet", "checkpoints", "SEEDVR2"] {
        let root = cfg.model_library.join(sub);
        let mut stack = vec![root.clone()];
        while let Some(d) = stack.pop() {
            let Ok(rd) = std::fs::read_dir(&d) else { continue };
            for e in rd.flatten() {
                let p = e.path();
                let Ok(md) = std::fs::metadata(&p) else { continue };
                if md.is_dir() {
                    stack.push(p);
                } else if matches!(p.extension().and_then(|x| x.to_str()), Some("safetensors" | "gguf" | "sft" | "ckpt")) {
                    if let Ok(rel) = p.strip_prefix(&cfg.model_library) {
                        rows.push(format!("{}\t{}", md.len(), rel.display()));
                    }
                }
            }
        }
    }
    rows.sort();
    std::fs::write(cfg.dir("registry-src").join("models.tsv"), rows.join("\n") + "\n")?;
    Ok(rows.len())
}
