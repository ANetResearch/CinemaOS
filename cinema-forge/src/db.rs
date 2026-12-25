use anyhow::Result;
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use serde_json::Value;
use std::path::Path;

pub fn now() -> String {
    chrono::Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string()
}

pub fn new_id(prefix: &str) -> String {
    let t = chrono::Utc::now().format("%Y%m%d-%H%M%S");
    let r: u32 = rand::random::<u32>() % 0x10000;
    format!("{prefix}-{t}-{r:04x}")
}

pub fn open(path: &Path) -> Result<Connection> {
    let c = Connection::open(path)?;
    c.execute_batch(
        "PRAGMA journal_mode=WAL;
         CREATE TABLE IF NOT EXISTS jobs(
           id TEXT PRIMARY KEY, kind TEXT NOT NULL, name TEXT NOT NULL, status TEXT NOT NULL,
           created TEXT NOT NULL, started TEXT, finished TEXT, params TEXT NOT NULL,
           progress TEXT NOT NULL DEFAULT '{}', pgid INTEGER, gpus TEXT, error TEXT, out_dir TEXT);
         CREATE TABLE IF NOT EXISTS datasets(
           id TEXT PRIMARY KEY, name TEXT NOT NULL, created TEXT NOT NULL, job_id TEXT,
           status TEXT NOT NULL, stats TEXT NOT NULL DEFAULT '{}', dir TEXT NOT NULL);
         CREATE TABLE IF NOT EXISTS evals(
           id TEXT PRIMARY KEY, job_id TEXT, model TEXT NOT NULL, dataset_id TEXT NOT NULL,
           created TEXT NOT NULL, report TEXT NOT NULL DEFAULT '{}');
         CREATE TABLE IF NOT EXISTS tests(
           id TEXT PRIMARY KEY, created TEXT NOT NULL, model TEXT NOT NULL, task TEXT NOT NULL, status TEXT NOT NULL,
           gpu INTEGER, t_start REAL, t_first REAL, t_end REAL, prompt_tokens INTEGER, completion_tokens INTEGER,
           ttft REAL, decode_tps REAL, prefill_tps REAL, seconds REAL, finish TEXT, json_strict INTEGER, json_valid INTEGER,
           validator_ok INTEGER, errors INTEGER, warnings INTEGER, request TEXT, output TEXT, check_json TEXT, error TEXT);",
    )?;
    Ok(c)
}

#[derive(Debug, Clone, Serialize)]
pub struct Job {
    pub id: String,
    pub kind: String,
    pub name: String,
    pub status: String,
    pub created: String,
    pub started: Option<String>,
    pub finished: Option<String>,
    pub params: Value,
    pub progress: Value,
    pub pgid: Option<i64>,
    pub gpus: Option<String>,
    pub error: Option<String>,
    pub out_dir: Option<String>,
}

fn row_job(r: &rusqlite::Row) -> rusqlite::Result<Job> {
    Ok(Job {
        id: r.get(0)?,
        kind: r.get(1)?,
        name: r.get(2)?,
        status: r.get(3)?,
        created: r.get(4)?,
        started: r.get(5)?,
        finished: r.get(6)?,
        params: serde_json::from_str(&r.get::<_, String>(7)?).unwrap_or(Value::Null),
        progress: serde_json::from_str(&r.get::<_, String>(8)?).unwrap_or(Value::Null),
        pgid: r.get(9)?,
        gpus: r.get(10)?,
        error: r.get(11)?,
        out_dir: r.get(12)?,
    })
}

const JOB_COLS: &str = "id,kind,name,status,created,started,finished,params,progress,pgid,gpus,error,out_dir";

pub fn insert_job(c: &Connection, id: &str, kind: &str, name: &str, params: &Value, out_dir: &str) -> Result<()> {
    c.execute(
        "INSERT INTO jobs(id,kind,name,status,created,params,out_dir) VALUES(?,?,?,?,?,?,?)",
        params![id, kind, name, "queued", now(), params.to_string(), out_dir],
    )?;
    Ok(())
}

pub fn job(c: &Connection, id: &str) -> Result<Option<Job>> {
    Ok(c.query_row(&format!("SELECT {JOB_COLS} FROM jobs WHERE id=?"), [id], row_job).optional()?)
}

pub fn jobs(c: &Connection, kind: Option<&str>, limit: usize) -> Result<Vec<Job>> {
    let mut out = vec![];
    match kind {
        Some(k) => {
            let mut st = c.prepare(&format!("SELECT {JOB_COLS} FROM jobs WHERE kind=? ORDER BY created DESC LIMIT ?"))?;
            for j in st.query_map(params![k, limit as i64], row_job)? {
                out.push(j?);
            }
        }
        None => {
            let mut st = c.prepare(&format!("SELECT {JOB_COLS} FROM jobs ORDER BY created DESC LIMIT ?"))?;
            for j in st.query_map(params![limit as i64], row_job)? {
                out.push(j?);
            }
        }
    }
    Ok(out)
}

pub fn set_status(c: &Connection, id: &str, status: &str, error: Option<&str>) -> Result<()> {
    let ts = now();
    match status {
        "running" => c.execute("UPDATE jobs SET status=?, started=COALESCE(started, ?) WHERE id=?", params![status, ts, id])?,
        "succeeded" | "failed" | "cancelled" => {
            c.execute("UPDATE jobs SET status=?, finished=?, error=? WHERE id=?", params![status, ts, error, id])?
        }
        _ => c.execute("UPDATE jobs SET status=? WHERE id=?", params![status, id])?,
    };
    Ok(())
}

pub fn set_progress(c: &Connection, id: &str, progress: &Value) -> Result<()> {
    c.execute("UPDATE jobs SET progress=? WHERE id=?", params![progress.to_string(), id])?;
    Ok(())
}

pub fn set_proc(c: &Connection, id: &str, pgid: Option<i64>, gpus: Option<&str>) -> Result<()> {
    c.execute("UPDATE jobs SET pgid=?, gpus=? WHERE id=?", params![pgid, gpus, id])?;
    Ok(())
}

#[derive(Debug, Clone, Serialize)]
pub struct Dataset {
    pub id: String,
    pub name: String,
    pub created: String,
    pub job_id: Option<String>,
    pub status: String,
    pub stats: Value,
    pub dir: String,
}

pub fn upsert_dataset(c: &Connection, d: &Dataset) -> Result<()> {
    c.execute(
        "INSERT INTO datasets(id,name,created,job_id,status,stats,dir) VALUES(?,?,?,?,?,?,?)
         ON CONFLICT(id) DO UPDATE SET status=excluded.status, stats=excluded.stats",
        params![d.id, d.name, d.created, d.job_id, d.status, d.stats.to_string(), d.dir],
    )?;
    Ok(())
}

fn row_ds(r: &rusqlite::Row) -> rusqlite::Result<Dataset> {
    Ok(Dataset {
        id: r.get(0)?,
        name: r.get(1)?,
        created: r.get(2)?,
        job_id: r.get(3)?,
        status: r.get(4)?,
        stats: serde_json::from_str(&r.get::<_, String>(5)?).unwrap_or(Value::Null),
        dir: r.get(6)?,
    })
}

pub fn datasets(c: &Connection) -> Result<Vec<Dataset>> {
    let mut st = c.prepare("SELECT id,name,created,job_id,status,stats,dir FROM datasets ORDER BY created DESC")?;
    let v = st.query_map([], row_ds)?.collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(v)
}

pub fn dataset(c: &Connection, id: &str) -> Result<Option<Dataset>> {
    Ok(c.query_row("SELECT id,name,created,job_id,status,stats,dir FROM datasets WHERE id=?", [id], row_ds).optional()?)
}

#[derive(Debug, Clone, Serialize)]
pub struct Eval {
    pub id: String,
    pub job_id: Option<String>,
    pub model: String,
    pub dataset_id: String,
    pub created: String,
    pub report: Value,
}

pub fn insert_eval(c: &Connection, e: &Eval) -> Result<()> {
    c.execute(
        "INSERT OR REPLACE INTO evals(id,job_id,model,dataset_id,created,report) VALUES(?,?,?,?,?,?)",
        params![e.id, e.job_id, e.model, e.dataset_id, e.created, e.report.to_string()],
    )?;
    Ok(())
}

pub fn evals(c: &Connection) -> Result<Vec<Eval>> {
    let mut st = c.prepare("SELECT id,job_id,model,dataset_id,created,report FROM evals ORDER BY created DESC")?;
    let v = st
        .query_map([], |r| {
            Ok(Eval {
                id: r.get(0)?,
                job_id: r.get(1)?,
                model: r.get(2)?,
                dataset_id: r.get(3)?,
                created: r.get(4)?,
                report: serde_json::from_str(&r.get::<_, String>(5)?).unwrap_or(Value::Null),
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(v)
}
