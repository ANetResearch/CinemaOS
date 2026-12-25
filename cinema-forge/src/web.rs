//! HTTP surface: the web console (static single-page app) and the JSON API
//! under /api/v1. Every route except /login, /api/v1/health and the static
//! assets requires the access key, as a Bearer token or a session cookie.
//!
//! The console addresses its pages, assets, API calls and redirects relative
//! to its root, and the session cookie carries no Path attribute, so the same
//! server works at "/" and below a path prefix that a reverse proxy strips
//! before forwarding.

use crate::builder::{default_quotas, BuildParams};
use crate::db;
use crate::gpu;
use crate::jobs::{self, EvalParams, TrainParams};
use crate::modeltest;
use crate::state::Ctx;
use axum::body::Body;
use axum::extract::{Path, Query, Request, State};
use axum::http::{header, HeaderMap, StatusCode, Uri};
use axum::middleware::{self, Next};
use axum::response::{Html, IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use axum::{Form, Json, Router};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::{Read, Seek, SeekFrom};
use std::sync::Arc;
use subtle::ConstantTimeEq;

type S = State<Arc<Ctx>>;

const INDEX: &str = include_str!("../assets/index.html");
const APP_JS: &str = include_str!("../assets/app.js");
const APP_CSS: &str = include_str!("../assets/app.css");
const LOGIN: &str = include_str!("../assets/login.html");
const FONT_CABIN: &[u8] = include_bytes!("../assets/fonts/cabin.woff2");
const FONT_CASLON: &[u8] = include_bytes!("../assets/fonts/libre-caslon-condensed.woff2");
const FONT_MONO: &[u8] = include_bytes!("../assets/fonts/dm-mono.woff2");
const FONT_LICENSE: &str = include_str!("../assets/fonts/OFL.txt");

pub struct ApiError(StatusCode, String);

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (self.0, Json(json!({"error": self.1}))).into_response()
    }
}

impl<E: std::fmt::Display> From<E> for ApiError {
    fn from(e: E) -> Self {
        ApiError(StatusCode::BAD_REQUEST, e.to_string())
    }
}

fn not_found(what: &str) -> ApiError {
    ApiError(StatusCode::NOT_FOUND, format!("{what} not found"))
}

type R<T> = Result<T, ApiError>;

pub fn router(ctx: Arc<Ctx>) -> Router {
    let api = Router::new()
        .route("/overview", get(overview))
        .route("/gpus", get(gpus))
        .route("/families", get(families))
        .route("/families/{id}", get(family))
        .route("/registry", get(registry))
        .route("/registry/entries/{id}", get(registry_entry))
        .route("/registry/build", post(registry_build))
        .route("/datasets", get(datasets).post(dataset_create))
        .route("/datasets/defaults", get(dataset_defaults))
        .route("/datasets/{id}", get(dataset))
        .route("/datasets/{id}/samples", get(dataset_samples))
        .route("/datasets/{id}/rejects", get(dataset_rejects))
        .route("/jobs", get(jobs_list))
        .route("/jobs/{id}", get(job))
        .route("/jobs/{id}/cancel", post(job_cancel))
        .route("/jobs/{id}/resume", post(job_resume))
        .route("/jobs/{id}/log", get(job_log))
        .route("/jobs/{id}/metrics", get(job_metrics))
        .route("/runs", get(runs).post(run_create))
        .route("/evals", get(evals).post(eval_create))
        .route("/validate", post(validate))
        .route("/compile/h3", post(compile_h3))
        .route("/resolve/selection", post(resolve_selection))
        .route("/teacher/usage", get(teacher_usage))
        .route("/test", get(test_status))
        .route("/test/load", post(test_load))
        .route("/test/unload", post(test_unload))
        .route("/test/runs", post(test_begin))
        .route("/test/runs/{id}", get(test_events))
        .route("/test/runs/{id}/cancel", post(test_cancel))
        .route("/test/history", get(test_history))
        .route("/test/samples", get(test_samples))
        .layer(middleware::from_fn_with_state(ctx.clone(), auth));
    let pages = Router::new()
        .route("/", get(index))
        .route("/{*path}", get(index))
        .layer(middleware::from_fn_with_state(ctx.clone(), auth_page));
    Router::new()
        .route("/login", get(login_page).post(login))
        .route("/logout", post(logout))
        .route("/assets/app.js", get(|| async { ([(header::CONTENT_TYPE, "application/javascript; charset=utf-8")], APP_JS) }))
        .route("/assets/app.css", get(|| async { ([(header::CONTENT_TYPE, "text/css; charset=utf-8")], APP_CSS) }))
        .route("/assets/fonts/{name}", get(font))
        .route("/api/v1/health", get(|| async { Json(json!({"status": "ok", "service": "cinema-forge", "version": env!("CARGO_PKG_VERSION")})) }))
        .nest("/api/v1", api)
        .merge(pages)
        .with_state(ctx)
}

fn authorized(ctx: &Ctx, h: &HeaderMap) -> bool {
    if let Some(v) = h.get(header::AUTHORIZATION).and_then(|v| v.to_str().ok()) {
        if let Some(k) = v.strip_prefix("Bearer ") {
            return k.as_bytes().ct_eq(ctx.access_key.as_bytes()).into();
        }
    }
    if let Some(c) = h.get(header::COOKIE).and_then(|v| v.to_str().ok()) {
        for part in c.split(';') {
            if let Some(t) = part.trim().strip_prefix("forge_session=") {
                return t.as_bytes().ct_eq(ctx.session_token.as_bytes()).into();
            }
        }
    }
    false
}

async fn auth(State(ctx): S, req: Request, next: Next) -> Response {
    if authorized(&ctx, req.headers()) {
        next.run(req).await
    } else {
        ApiError(StatusCode::UNAUTHORIZED, "access key required".into()).into_response()
    }
}

async fn auth_page(State(ctx): S, req: Request, next: Next) -> Response {
    if authorized(&ctx, req.headers()) {
        next.run(req).await
    } else {
        Redirect::to(&format!("{}login", to_root(req.uri().path()))).into_response()
    }
}

/// Relative reference from a request path to the console root: "./" for a
/// path directly below the root, "../" repeated once per further level.
/// Redirects and the page's base URL use it instead of absolute paths.
fn to_root(path: &str) -> String {
    match path.matches('/').count().saturating_sub(1) {
        0 => "./".to_string(),
        n => "../".repeat(n),
    }
}

async fn index(uri: Uri) -> Html<String> {
    Html(INDEX.replace("{{BASE}}", &to_root(uri.path())))
}

async fn font(Path(name): Path<String>) -> Response {
    let (body, kind): (&'static [u8], &str) = match name.as_str() {
        "cabin.woff2" => (FONT_CABIN, "font/woff2"),
        "libre-caslon-condensed.woff2" => (FONT_CASLON, "font/woff2"),
        "dm-mono.woff2" => (FONT_MONO, "font/woff2"),
        "OFL.txt" => (FONT_LICENSE.as_bytes(), "text/plain; charset=utf-8"),
        _ => return StatusCode::NOT_FOUND.into_response(),
    };
    ([(header::CONTENT_TYPE, kind), (header::CACHE_CONTROL, "public, max-age=604800")], body).into_response()
}

async fn login_page() -> Html<String> {
    Html(LOGIN.replace("{{ERROR}}", ""))
}

#[derive(Deserialize)]
struct LoginForm {
    key: String,
}

async fn login(State(ctx): S, Form(f): Form<LoginForm>) -> Response {
    if bool::from(f.key.trim().as_bytes().ct_eq(ctx.access_key.as_bytes())) {
        // No Path attribute: the cookie defaults to the directory of the
        // sign-in URL, which is the console root with or without a prefix.
        let cookie = format!("forge_session={}; HttpOnly; SameSite=Strict; Max-Age=2592000", ctx.session_token);
        Response::builder().status(StatusCode::SEE_OTHER).header(header::LOCATION, "./").header(header::SET_COOKIE, cookie).body(Body::empty()).unwrap()
    } else {
        Html(LOGIN.replace("{{ERROR}}", "<p class=\"error\">The access key is not valid.</p>")).into_response()
    }
}

async fn logout() -> Response {
    Response::builder()
        .status(StatusCode::SEE_OTHER)
        .header(header::LOCATION, "login")
        .header(header::SET_COOKIE, "forge_session=; HttpOnly; SameSite=Strict; Max-Age=0")
        .body(Body::empty())
        .unwrap()
}

// ---------------------------------------------------------------- handlers

async fn overview(State(ctx): S) -> R<Json<Value>> {
    let reg = ctx.registry();
    let jobs = ctx.try_db(|c| db::jobs(c, None, 20))?;
    let ds = ctx.try_db(db::datasets)?;
    let ev = ctx.try_db(db::evals)?;
    let g = gpu::query(&ctx.cfg.gpu, &[]).await;
    Ok(Json(json!({
        "service": {"version": env!("CARGO_PKG_VERSION"), "protocol": cinema_ir::PROTOCOL, "teacher": ctx.teacher.as_ref().map(|t| t.model().to_string()), "base_model": ctx.cfg.base_model},
        "registry": {"version": reg.version, "families": reg.families.len(), "entries": reg.entries.len(),
            "models_local": reg.entries.iter().filter(|e| e.kind == "model" && e.usable()).count(),
            "loras_local": reg.entries.iter().filter(|e| e.kind == "lora" && e.availability == "local" && e.usable()).count(),
            "loras_catalog": reg.entries.iter().filter(|e| e.kind == "lora" && e.availability == "catalog").count()},
        "gpus": {"total": g.len(), "allowed": g.iter().filter(|x| x.allowed).count(), "eligible": g.iter().filter(|x| x.eligible).count()},
        "datasets": ds.len(),
        "evals": ev.len(),
        "jobs": jobs,
        "teacher_usage": ctx.teacher.as_ref().map(|t| t.usage.snapshot()),
    })))
}

async fn gpus(State(ctx): S) -> Json<Value> {
    let g = gpu::query(&ctx.cfg.gpu, &[]).await;
    Json(json!({"policy": {"allowed": ctx.cfg.gpu.allowed, "min_free_gib": ctx.cfg.gpu.min_free_gib, "max_util": ctx.cfg.gpu.max_util, "headroom_gib": ctx.cfg.gpu.headroom_gib}, "gpus": g}))
}

async fn families(State(ctx): S) -> Json<Value> {
    let reg = ctx.registry();
    Json(json!({"families": reg.families}))
}

async fn family(State(ctx): S, Path(id): Path<String>) -> R<Json<Value>> {
    let reg = ctx.registry();
    let f = reg.family(&id).ok_or_else(|| not_found("family"))?;
    let entries: Vec<_> = reg.entries.iter().filter(|e| e.base_family == id).map(|e| e.candidate_view()).collect();
    Ok(Json(json!({"family": f, "card": f.card(), "entries": entries})))
}

#[derive(Deserialize)]
struct RegQ {
    family: Option<String>,
    #[serde(rename = "type")]
    kind: Option<String>,
    availability: Option<String>,
    status: Option<String>,
    q: Option<String>,
    offset: Option<usize>,
    limit: Option<usize>,
}

async fn registry(State(ctx): S, Query(q): Query<RegQ>) -> Json<Value> {
    let reg = ctx.registry();
    let needle = q.q.as_ref().map(|s| s.to_lowercase());
    let it: Vec<_> = reg
        .entries
        .iter()
        .filter(|e| q.family.as_ref().map(|f| &e.base_family == f).unwrap_or(true))
        .filter(|e| q.kind.as_ref().map(|k| &e.kind == k).unwrap_or(true))
        .filter(|e| q.availability.as_ref().map(|a| &e.availability == a).unwrap_or(true))
        .filter(|e| q.status.as_ref().map(|s| &e.status == s).unwrap_or(true))
        .filter(|e| needle.as_ref().map(|n| e.id.to_lowercase().contains(n) || e.display_name.to_lowercase().contains(n)).unwrap_or(true))
        .collect();
    let total = it.len();
    let off = q.offset.unwrap_or(0);
    let lim = q.limit.unwrap_or(100).min(1000);
    let page: Vec<_> = it.into_iter().skip(off).take(lim).collect();
    Json(json!({"version": reg.version, "total": total, "offset": off, "entries": page}))
}

async fn registry_entry(State(ctx): S, Path(id): Path<String>) -> R<Json<Value>> {
    let reg = ctx.registry();
    let e = reg.get(&id).ok_or_else(|| not_found("entry"))?;
    Ok(Json(json!({"entry": e, "candidate_view": e.candidate_view()})))
}

async fn registry_build(State(ctx): S) -> R<Json<Value>> {
    let id = jobs::start_registry(ctx)?;
    Ok(Json(json!({"job_id": id})))
}

async fn datasets(State(ctx): S) -> R<Json<Value>> {
    Ok(Json(json!({"datasets": ctx.try_db(db::datasets)?})))
}

async fn dataset_defaults() -> Json<Value> {
    Json(json!({"name": "cinema9b-v0.2", "quotas": default_quotas(), "effort": "high", "eval_percent": 3, "eval_min": crate::builder::default_eval_min(), "seed": 20261225u64, "max_tokens": 24000}))
}

async fn dataset_create(State(ctx): S, Json(p): Json<BuildParams>) -> R<Json<Value>> {
    if ctx.teacher.is_none() {
        return Err(ApiError(StatusCode::CONFLICT, "teacher is not configured".into()));
    }
    let (job, ds) = jobs::start_dataset(ctx, p)?;
    Ok(Json(json!({"job_id": job, "dataset_id": ds})))
}

async fn dataset(State(ctx): S, Path(id): Path<String>) -> R<Json<Value>> {
    let d = ctx.try_db(|c| db::dataset(c, &id))?.ok_or_else(|| not_found("dataset"))?;
    let live = crate::builder::summarize(std::path::Path::new(&d.dir)).unwrap_or(json!({}));
    Ok(Json(json!({"dataset": d, "live": live})))
}

#[derive(Deserialize)]
struct SampleQ {
    task: Option<String>,
    split: Option<String>,
    level: Option<String>,
    offset: Option<usize>,
    limit: Option<usize>,
}

fn read_jsonl_filtered(path: &std::path::Path, q: &SampleQ) -> (usize, Vec<Value>) {
    let s = std::fs::read_to_string(path).unwrap_or_default();
    let off = q.offset.unwrap_or(0);
    let lim = q.limit.unwrap_or(20).min(200);
    let mut total = 0;
    let mut out = vec![];
    for line in s.lines() {
        let Ok(v) = serde_json::from_str::<Value>(line) else { continue };
        let task = v["task"].as_str().or(v["spec"]["task"].as_str()).unwrap_or("");
        if q.task.as_ref().map(|t| t != task).unwrap_or(false) {
            continue;
        }
        if q.split.as_ref().map(|t| Some(t.as_str()) != v["split"].as_str().or(v["spec"]["split"].as_str())).unwrap_or(false) {
            continue;
        }
        if q.level.as_ref().map(|t| Some(t.as_str()) != v["level"].as_str()).unwrap_or(false) {
            continue;
        }
        if total >= off && out.len() < lim {
            out.push(v);
        }
        total += 1;
    }
    (total, out)
}

async fn dataset_samples(State(ctx): S, Path(id): Path<String>, Query(q): Query<SampleQ>) -> R<Json<Value>> {
    let d = ctx.try_db(|c| db::dataset(c, &id))?.ok_or_else(|| not_found("dataset"))?;
    let (total, items) = read_jsonl_filtered(&std::path::Path::new(&d.dir).join("samples.jsonl"), &q);
    Ok(Json(json!({"total": total, "samples": items})))
}

async fn dataset_rejects(State(ctx): S, Path(id): Path<String>, Query(q): Query<SampleQ>) -> R<Json<Value>> {
    let d = ctx.try_db(|c| db::dataset(c, &id))?.ok_or_else(|| not_found("dataset"))?;
    let (total, items) = read_jsonl_filtered(&std::path::Path::new(&d.dir).join("rejects.jsonl"), &q);
    Ok(Json(json!({"total": total, "rejects": items})))
}

#[derive(Deserialize)]
struct JobsQ {
    kind: Option<String>,
    limit: Option<usize>,
}

async fn jobs_list(State(ctx): S, Query(q): Query<JobsQ>) -> R<Json<Value>> {
    Ok(Json(json!({"jobs": ctx.try_db(|c| db::jobs(c, q.kind.as_deref(), q.limit.unwrap_or(100)))?})))
}

async fn job(State(ctx): S, Path(id): Path<String>) -> R<Json<Value>> {
    let j = ctx.try_db(|c| db::job(c, &id))?.ok_or_else(|| not_found("job"))?;
    Ok(Json(json!({"job": j})))
}

async fn job_cancel(State(ctx): S, Path(id): Path<String>) -> R<Json<Value>> {
    jobs::cancel(&ctx, &id)?;
    Ok(Json(json!({"ok": true})))
}

async fn job_resume(State(ctx): S, Path(id): Path<String>) -> R<Json<Value>> {
    jobs::resume(ctx, &id)?;
    Ok(Json(json!({"ok": true})))
}

async fn job_log(State(ctx): S, Path(id): Path<String>, Query(q): Query<HashMap<String, String>>) -> R<Json<Value>> {
    let j = ctx.try_db(|c| db::job(c, &id))?.ok_or_else(|| not_found("job"))?;
    let p = std::path::PathBuf::from(j.out_dir.unwrap_or_default()).join("log.txt");
    let tail: u64 = q.get("bytes").and_then(|x| x.parse().ok()).unwrap_or(32768).min(1 << 20);
    let mut text = String::new();
    if let Ok(mut f) = std::fs::File::open(&p) {
        let len = f.metadata().map(|m| m.len()).unwrap_or(0);
        let _ = f.seek(SeekFrom::Start(len.saturating_sub(tail)));
        let mut buf = vec![];
        let _ = f.read_to_end(&mut buf);
        text = String::from_utf8_lossy(&buf).to_string();
    }
    Ok(Json(json!({"log": text})))
}

async fn job_metrics(State(ctx): S, Path(id): Path<String>) -> R<Json<Value>> {
    let j = ctx.try_db(|c| db::job(c, &id))?.ok_or_else(|| not_found("job"))?;
    let p = std::path::PathBuf::from(j.out_dir.unwrap_or_default()).join("metrics.jsonl");
    let s = std::fs::read_to_string(p).unwrap_or_default();
    let mut train = vec![];
    let mut eval = vec![];
    for l in s.lines() {
        if let Ok(v) = serde_json::from_str::<Value>(l) {
            match v["kind"].as_str() {
                Some("train") => train.push(v),
                Some("eval") => eval.push(v),
                _ => {}
            }
        }
    }
    // Thin long curves for the browser.
    let stride = (train.len() / 2000).max(1);
    let train: Vec<_> = train.into_iter().enumerate().filter(|(i, _)| i % stride == 0).map(|(_, v)| v).collect();
    Ok(Json(json!({"train": train, "eval": eval})))
}

async fn runs(State(ctx): S) -> R<Json<Value>> {
    Ok(Json(json!({"runs": ctx.try_db(|c| db::jobs(c, Some("train"), 200))?})))
}

async fn run_create(State(ctx): S, Json(p): Json<TrainParams>) -> R<Json<Value>> {
    Ok(Json(json!({"job_id": jobs::start_train(ctx, p)?})))
}

async fn evals(State(ctx): S) -> R<Json<Value>> {
    Ok(Json(json!({"evals": ctx.try_db(db::evals)?, "jobs": ctx.try_db(|c| db::jobs(c, Some("eval"), 200))?})))
}

async fn eval_create(State(ctx): S, Json(p): Json<EvalParams>) -> R<Json<Value>> {
    Ok(Json(json!({"job_id": jobs::start_eval(ctx, p)?})))
}

#[derive(Deserialize)]
struct ValidateReq {
    task: String,
    #[serde(default)]
    input: Value,
    output: Value,
}

async fn validate(State(ctx): S, Json(r): Json<ValidateReq>) -> Json<Value> {
    let reg = ctx.registry();
    let output = match &r.output {
        Value::String(s) => crate::teacher::parse_json(s).unwrap_or(Value::Null),
        v => v.clone(),
    };
    let rep = cinema_ir::validate::validate(&r.task, &r.input, &output, &reg);
    Json(json!({"report": rep}))
}

async fn compile_h3(Json(v): Json<Value>) -> R<Json<Value>> {
    let o = v.get("output").unwrap_or(&v);
    let text = cinema_ir::h3::render(o).map_err(|e| ApiError(StatusCode::UNPROCESSABLE_ENTITY, e))?;
    Ok(Json(json!({"text": text})))
}

#[derive(Deserialize)]
struct ResolveReq {
    selection: Value,
    #[serde(default)]
    need: Value,
}

async fn resolve_selection(State(ctx): S, Json(r): Json<ResolveReq>) -> Json<Value> {
    let reg = ctx.registry();
    Json(json!({"resolved": cinema_ir::compile::resolve_selection(&r.selection, &r.need, &reg)}))
}

async fn teacher_usage(State(ctx): S) -> Json<Value> {
    Json(json!({"model": ctx.teacher.as_ref().map(|t| t.model().to_string()), "usage": ctx.teacher.as_ref().map(|t| t.usage.snapshot())}))
}

// ---------------------------------------------------------------- model test

async fn test_status(State(ctx): S) -> Json<Value> {
    Json(modeltest::status(&ctx).await)
}

async fn test_load(State(ctx): S) -> R<Json<Value>> {
    let w = modeltest::start(&ctx).await.map_err(|e| ApiError(StatusCode::CONFLICT, e.to_string()))?;
    Ok(Json(json!({"ok": true, "gpu": w.gpu, "cap_gib": w.cap_gib})))
}

async fn test_unload(State(ctx): S) -> Json<Value> {
    Json(json!({"ok": true, "stopped": modeltest::stop(&ctx)}))
}

async fn test_begin(State(ctx): S, Json(r): Json<modeltest::TestReq>) -> R<Json<Value>> {
    let id = modeltest::begin(ctx, r).map_err(|e| ApiError(if e.to_string().contains("still running") { StatusCode::CONFLICT } else { StatusCode::BAD_REQUEST }, e.to_string()))?;
    Ok(Json(json!({"test_id": id})))
}

#[derive(Deserialize)]
struct SinceQ {
    since: Option<usize>,
}

async fn test_events(State(ctx): S, Path(id): Path<String>, Query(q): Query<SinceQ>) -> R<Json<Value>> {
    Ok(Json(modeltest::events(&ctx, &id, q.since.unwrap_or(0)).map_err(|e| ApiError(StatusCode::NOT_FOUND, e.to_string()))?))
}

async fn test_cancel(Path(id): Path<String>) -> R<Json<Value>> {
    modeltest::cancel(&id).map_err(|e| ApiError(StatusCode::NOT_FOUND, e.to_string()))?;
    Ok(Json(json!({"ok": true})))
}

#[derive(Deserialize)]
struct HistoryQ {
    minutes: Option<u64>,
}

async fn test_history(State(ctx): S, Query(q): Query<HistoryQ>) -> R<Json<Value>> {
    Ok(Json(modeltest::history(&ctx, q.minutes.unwrap_or(60))?))
}

#[derive(Deserialize)]
struct TestSamplesQ {
    dataset: String,
    task: Option<String>,
    generator: Option<String>,
    level: Option<String>,
    index: Option<usize>,
}

async fn test_samples(State(ctx): S, Query(q): Query<TestSamplesQ>) -> R<Json<Value>> {
    let ne = |s: &Option<String>| s.as_deref().filter(|x| !x.is_empty()).map(str::to_string);
    let (t, g, l) = (ne(&q.task), ne(&q.generator), ne(&q.level));
    Ok(Json(modeltest::samples(&ctx, &q.dataset, t.as_deref(), g.as_deref(), l.as_deref(), q.index.unwrap_or(0)).await?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn relative_reference_to_root() {
        assert_eq!(to_root("/"), "./");
        assert_eq!(to_root("/login"), "./");
        assert_eq!(to_root("/favicon.ico"), "./");
        assert_eq!(to_root("/a/"), "../");
        assert_eq!(to_root("/a/b"), "../");
        assert_eq!(to_root("/a/b/c"), "../../");
    }

    #[test]
    fn console_assets_use_relative_urls_and_english_text() {
        for (name, text) in [("index.html", INDEX), ("login.html", LOGIN), ("app.js", APP_JS), ("app.css", APP_CSS)] {
            assert!(!text.chars().any(|c| ('\u{4e00}'..='\u{9fff}').contains(&c)), "{name} contains CJK text");
            for attr in ["href=\"/", "src=\"/", "action=\"/", "url(/", "fetch(\"/", "href = \"/"] {
                assert!(!text.contains(attr), "{name} contains an absolute URL ({attr})");
            }
        }
        assert!(INDEX.contains("<base href=\"{{BASE}}\">"));
    }
}
