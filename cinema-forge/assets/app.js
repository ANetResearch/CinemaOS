"use strict";
// Cinema Forge console. Talks only to the JSON API with the session cookie.
// Every URL is relative to the console root (the document base), so the
// console works both at "/" and below a path prefix added by a reverse proxy.

const $ = (s, el = document) => el.querySelector(s);
const view = () => $("#view");
const esc = (s) => String(s ?? "").replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" }[c]));
const fmt = (n, d = 0) => (n === null || n === undefined || Number.isNaN(n) ? "—" : Number(n).toLocaleString("en-GB", { maximumFractionDigits: d, minimumFractionDigits: d }));
const pct = (x) => (x === null || x === undefined ? "—" : (x * 100).toFixed(1) + "%");
const STATUS = { queued: "Queued", waiting: "Waiting for resources", starting: "Starting", running: "Running", succeeded: "Succeeded", failed: "Failed", cancelled: "Cancelled", interrupted: "Interrupted", building: "Building", ready: "Ready", partial: "Partially complete" };
const KIND = { dataset_build: "Dataset build", registry_build: "Registry build", train: "Training", eval: "Evaluation" };
const REG_STATUS = { screened: "Screened", profiled: "Profiled", excluded: "Excluded" };
const badge = (s) => `<span class="badge st-${esc(s)}">${esc(STATUS[s] || s)}</span>`;
const ROOT = new URL(".", document.baseURI).href.replace(/\/$/, "");
let timer = null;
// Navigation counter: a response that arrives after the user has moved to
// another page is dropped, so a slow page never overwrites the current one.
let NAV = 0;

async function api(path, opt = {}) {
  const n = NAV;
  const r = await fetch("api/v1" + path, { headers: { "Content-Type": "application/json" }, credentials: "same-origin", ...opt });
  if (r.status === 401) { location.href = "login"; throw new Error("Authentication required."); }
  const j = await r.json().catch(() => ({}));
  if (n !== NAV) throw Object.assign(new Error("The page changed before the response arrived."), { navigated: true });
  if (!r.ok) throw new Error(j.error || r.statusText);
  return j;
}
const post = (p, body) => api(p, { method: "POST", body: JSON.stringify(body ?? {}) });

function every(ms, fn) { clearInterval(timer); timer = setInterval(() => { if (!document.hidden) fn().catch(() => {}); }, ms); }

// Render a page into #view; wide tables scroll inside their own frame.
function show(html) {
  const v = view();
  v.innerHTML = html;
  for (const t of v.querySelectorAll("table")) {
    if (t.parentElement.classList.contains("wrap")) continue;
    const w = document.createElement("div");
    w.className = "wrap";
    t.replaceWith(w);
    w.append(t);
  }
}

// ---------------------------------------------------------------- chart

// Line chart with one y-axis, hairline grid, 2px lines, direct end labels,
// a legend, and a crosshair tooltip. series: [{name, label, color, points:[[x,y]]}]
function lineChart(el, series, { xLabel = "Step", yLabel = "Loss", height = 300 } = {}) {
  const all = series.flatMap((s) => s.points);
  if (!all.length) { el.innerHTML = `<p class="muted">No data yet.</p>`; return; }
  const cs = getComputedStyle(el);
  const inner = el.clientWidth - parseFloat(cs.paddingLeft || 0) - parseFloat(cs.paddingRight || 0);
  const W = Math.max(480, inner || 720), H = height, m = { l: 60, r: 136, t: 26, b: 42 };
  const xs = all.map((p) => p[0]), ys = all.map((p) => p[1]);
  const x0 = Math.min(...xs), x1 = Math.max(...xs) || 1;
  let y0 = Math.min(...ys), y1 = Math.max(...ys);
  const pad = (y1 - y0) * 0.08 || 0.1; y0 = Math.max(0, y0 - pad); y1 = y1 + pad;
  const X = (v) => m.l + ((v - x0) / (x1 - x0 || 1)) * (W - m.l - m.r);
  const Y = (v) => H - m.b - ((v - y0) / (y1 - y0 || 1)) * (H - m.t - m.b);
  const ticks = (a, b, n) => { const st = niceStep((b - a) / n); const out = []; for (let v = Math.ceil(a / st) * st; v <= b + 1e-9; v += st) out.push(+v.toFixed(10)); return out; };
  let g = "";
  for (const t of ticks(y0, y1, 5)) g += `<line x1="${m.l}" x2="${W - m.r}" y1="${Y(t)}" y2="${Y(t)}" stroke="var(--grid)" stroke-width="1"/><text x="${m.l - 10}" y="${Y(t) + 4}" text-anchor="end" font-size="13" fill="var(--ink2)">${fmtTick(t)}</text>`;
  for (const t of ticks(x0, x1, 6)) g += `<text x="${X(t)}" y="${H - m.b + 18}" text-anchor="middle" font-size="13" fill="var(--ink2)">${fmt(t)}</text>`;
  g += `<line x1="${m.l}" x2="${W - m.r}" y1="${H - m.b}" y2="${H - m.b}" stroke="var(--axis)"/>`;
  g += `<text x="${(m.l + W - m.r) / 2}" y="${H - 4}" text-anchor="middle" font-size="13" fill="var(--ink2)">${esc(xLabel)}</text>`;
  g += `<text x="0" y="${m.t - 2}" font-size="13" fill="var(--ink2)">${esc(yLabel)}</text>`;
  let lines = "", labels = [];
  for (const s of series) {
    if (!s.points.length) continue;
    const d = s.points.map((p, i) => `${i ? "L" : "M"}${X(p[0]).toFixed(1)},${Y(p[1]).toFixed(1)}`).join("");
    lines += `<path d="${d}" fill="none" stroke="${s.color}" stroke-width="2" stroke-linejoin="round" stroke-linecap="round"/>`;
    if (s.points.length < 40) lines += s.points.map((p) => `<circle cx="${X(p[0])}" cy="${Y(p[1])}" r="4" fill="${s.color}" stroke="var(--surface)" stroke-width="2"/>`).join("");
    const last = s.points[s.points.length - 1];
    labels.push({ y: Y(last[1]), x: X(last[0]), text: `${s.label || s.name} ${fmtTick(last[1])}`, color: s.color });
  }
  labels.sort((a, b) => a.y - b.y);
  for (let i = 1; i < labels.length; i++) if (labels[i].y - labels[i - 1].y < 16) labels[i].y = labels[i - 1].y + 16;
  const lab = labels.map((l) => `<text x="${W - m.r + 10}" y="${l.y + 4}" font-size="13" fill="var(--ink)">${esc(l.text)}</text>`).join("");
  el.innerHTML = `<div class="legend">${series.map((s) => `<span><i style="background:${s.color}"></i>${esc(s.name)}</span>`).join("")}</div>
    <div class="chart"><svg viewBox="0 0 ${W} ${H}" role="img" aria-label="${esc(yLabel)} curve">${g}${lines}${lab}
    <line class="xh" y1="${m.t}" y2="${H - m.b}" stroke="var(--axis)" stroke-dasharray="3 3" style="display:none"/>
    <rect x="${m.l}" y="${m.t}" width="${W - m.l - m.r}" height="${H - m.t - m.b}" fill="transparent"/></svg><div class="tip"></div></div>`;
  const svg = $("svg", el), tip = $(".tip", el), xh = $(".xh", el);
  svg.addEventListener("mousemove", (ev) => {
    const r = svg.getBoundingClientRect(), sx = ((ev.clientX - r.left) / r.width) * W;
    if (sx < m.l || sx > W - m.r) { tip.style.display = "none"; xh.style.display = "none"; return; }
    const xv = x0 + ((sx - m.l) / (W - m.l - m.r)) * (x1 - x0);
    const rows = series.map((s) => { let best = null; for (const p of s.points) if (!best || Math.abs(p[0] - xv) < Math.abs(best[0] - xv)) best = p; return best ? { s, p: best } : null; }).filter(Boolean);
    if (!rows.length) return;
    const px = rows[0].p[0];
    xh.setAttribute("x1", X(px)); xh.setAttribute("x2", X(px)); xh.style.display = "";
    tip.innerHTML = `<div class="muted">${esc(xLabel)} ${fmt(px)}</div>` + rows.map((r) => `<div><i style="display:inline-block;width:9px;height:9px;border-radius:50%;background:${r.s.color};margin-right:8px"></i>${esc(r.s.name)} <b>${fmtTick(r.p[1])}</b></div>`).join("");
    tip.style.display = "block";
    const left = (X(px) / W) * r.width;
    tip.style.left = Math.min(left + 12, r.width - tip.offsetWidth - 4) + "px"; tip.style.top = "8px";
  });
  svg.addEventListener("mouseleave", () => { tip.style.display = "none"; xh.style.display = "none"; });
}
function niceStep(raw) { const p = Math.pow(10, Math.floor(Math.log10(raw || 1))); const f = raw / p; return (f < 1.5 ? 1 : f < 3 ? 2 : f < 7 ? 5 : 10) * p; }
function fmtTick(v) { const a = Math.abs(v); return a >= 100 ? fmt(v) : a >= 1 ? v.toFixed(2) : v.toFixed(3); }

// ---------------------------------------------------------------- pages

const pages = {};

pages.overview = async () => {
  const o = await api("/overview");
  const r = o.registry, t = o.teacher_usage || {};
  show(`<h1>Overview</h1><p class="sub">Protocol ${esc(o.service.protocol)} · Service version ${esc(o.service.version)} · Teacher model ${esc(o.service.teacher || "not configured")}</p>
  <div class="tiles">
    <div class="card tile"><div class="k">Registry version</div><div class="v mono">${esc(r.version)}</div><div class="d">${fmt(r.families)} model families</div></div>
    <div class="card tile"><div class="k">Local base models</div><div class="v">${fmt(r.models_local)}</div></div>
    <div class="card tile"><div class="k">Local LoRAs</div><div class="v">${fmt(r.loras_local)}</div><div class="d">${fmt(r.loras_catalog)} catalogue entries</div></div>
    <div class="card tile"><div class="k">Available GPUs</div><div class="v">${fmt(o.gpus.eligible)} / ${fmt(o.gpus.allowed)}</div><div class="d">${fmt(o.gpus.allowed)} permitted of ${fmt(o.gpus.total)} installed</div></div>
    <div class="card tile"><div class="k">Datasets</div><div class="v">${fmt(o.datasets)}</div></div>
    <div class="card tile"><div class="k">Teacher calls</div><div class="v">${fmt(t.calls)}</div><div class="d">${fmt(t.failures)} failed · ${fmt(t.completion_tokens)} output tokens</div></div>
  </div>
  <h2>Recent jobs</h2>${jobsTable(o.jobs)}`);
  every(15000, pages.overview);
};

function jobsTable(jobs) {
  if (!jobs.length) return `<p class="muted">No jobs.</p>`;
  return `<table><thead><tr><th>Job</th><th>Kind</th><th>Name</th><th>Status</th><th>Progress</th><th>Created (UTC)</th><th>GPUs</th></tr></thead><tbody>${jobs.map((j) => `<tr><td><a class="mono" href="#/jobs/${esc(j.id)}">${esc(j.id)}</a></td><td>${esc(KIND[j.kind] || j.kind)}</td><td>${esc(j.name)}</td><td>${badge(j.status)}</td><td>${progressCell(j)}</td><td class="mono">${esc(j.created)}</td><td class="mono">${esc(j.gpus || "—")}</td></tr>`).join("")}</tbody></table>`;
}

function progressCell(j) {
  const p = j.progress || {};
  if (j.kind === "dataset_build" && p.specs_total) { const f = p.specs_done / p.specs_total; return `<div class="bar" title="${fmt(p.specs_done)} / ${fmt(p.specs_total)}"><i style="width:${(f * 100).toFixed(1)}%"></i></div><span class="muted">${fmt(p.specs_done)} / ${fmt(p.specs_total)}</span>`; }
  if (j.kind === "train" && p.train) { const t = p.train; const f = t.total_steps ? t.step / t.total_steps : 0; return `<div class="bar"><i style="width:${(f * 100).toFixed(1)}%"></i></div><span class="muted">Step ${fmt(t.step)} / ${fmt(t.total_steps)} · Loss ${fmtTick(t.loss)}</span>`; }
  if (p.waiting) return `<span class="muted">Waiting for an available GPU</span>`;
  return "—";
}

pages.gpus = async () => {
  const g = await api("/gpus");
  const p = g.policy;
  show(`<h1>Compute</h1><p class="sub">Only GPUs on the allowed list are used. A GPU is considered available when at least ${fmt(p.min_free_gib)} GiB of memory is free and its utilisation does not exceed ${fmt(p.max_util)}%. ${fmt(p.headroom_gib)} GiB of memory is reserved for other users. Existing processes are never pre-empted or terminated.</p>
  <table><thead><tr><th>Index</th><th>Model</th><th class="num">Memory used (GiB)</th><th class="num">Memory total (GiB)</th><th class="num">Utilisation</th><th class="num">Processes</th><th>Allowed</th><th>Available</th></tr></thead><tbody>
  ${g.gpus.map((x) => `<tr><td class="mono">${x.index}</td><td>${esc(x.name)}</td><td class="num">${fmt(x.mem_used_mib / 1024, 1)}</td><td class="num">${fmt(x.mem_total_mib / 1024, 1)}</td><td class="num">${x.util}%</td><td class="num">${x.processes}</td><td>${x.allowed ? "Yes" : "No"}</td><td>${x.eligible ? `<span class="ok">Yes</span>` : x.reserved_by ? `In use by ${esc(x.reserved_by)}` : "No"}</td></tr>`).join("")}</tbody></table>`);
  every(10000, pages.gpus);
};

pages.registry = async (args) => {
  const q = new URLSearchParams(args || "");
  const [fams, res] = await Promise.all([api("/families"), api("/registry?" + q.toString())]);
  const off = +(q.get("offset") || 0);
  const sel = (name, opts) => `<select name="${name}"><option value="">All</option>${opts.map(([v, t]) => `<option value="${esc(v)}" ${q.get(name) === v ? "selected" : ""}>${esc(t)}</option>`).join("")}</select>`;
  show(`<h1>Model registry</h1><p class="sub">Version <span class="mono">${esc(res.version)}</span>. Local entries can be executed directly. Catalogue entries carry metadata only; in planning they can only be rejected or listed for acquisition.</p>
  <form class="row" id="rf">
    <label>Family${sel("family", fams.families.map((f) => [f.family, f.display_name]))}</label>
    <label>Type${sel("type", [["model", "Base model"], ["lora", "LoRA"]])}</label>
    <label>Availability${sel("availability", [["local", "Local"], ["catalog", "Catalogue"]])}</label>
    <label>Status${sel("status", [["screened", "Screened"], ["profiled", "Profiled"], ["excluded", "Excluded"]])}</label>
    <label>Name<input name="q" value="${esc(q.get("q") || "")}"></label>
    <button>Apply filters</button>
    <button type="button" class="ghost" id="rb">Rebuild registry</button>
  </form>
  <p class="muted">${fmt(res.total)} entries</p>
  <table><thead><tr><th>Entry</th><th>Type</th><th>Family</th><th>Tasks</th><th>Function classes</th><th>Weight range</th><th>Availability</th><th>Licence</th><th>Status</th></tr></thead><tbody>
  ${res.entries.map((e) => `<tr><td><div>${esc(e.display_name)}</div><div class="mono muted">${esc(e.id)}</div></td><td>${e.type === "model" ? "Base model" : "LoRA"}</td><td>${esc(e.base_family)}${e.variant ? `<div class="muted">${esc(e.variant)}</div>` : ""}</td><td>${esc((e.compatible_tasks || []).join(", "))}</td><td>${esc((e.function_classes || []).join(", "))}${e.experts ? `<div class="muted">${esc(e.experts)}</div>` : ""}</td><td class="mono">${e.weight_range ? `${e.weight_range.min}–${e.weight_range.max} (${e.weight_range.recommended} recommended)` : "—"}</td><td>${e.availability === "local" ? "Local" : "Catalogue"}</td><td>${esc(e.license?.class || "unknown")}</td><td>${esc(REG_STATUS[e.status] || e.status)}</td></tr>`).join("")}</tbody></table>
  <div class="pager">${off > 0 ? `<button class="ghost" id="prev">Previous page</button>` : ""}${off + 100 < res.total ? `<button class="ghost" id="next">Next page</button>` : ""}</div>`);
  const go = (o) => { const f = new FormData($("#rf")); const p = new URLSearchParams(); for (const [k, v] of f) if (v) p.set(k, v); if (o) p.set("offset", o); location.hash = "#/registry?" + p.toString(); };
  $("#rf").onsubmit = (e) => { e.preventDefault(); go(0); };
  $("#prev") && ($("#prev").onclick = () => go(Math.max(0, off - 100)));
  $("#next") && ($("#next").onclick = () => go(off + 100));
  $("#rb").onclick = async () => { const r = await post("/registry/build"); location.hash = "#/jobs/" + r.job_id; };
};

pages.datasets = async () => {
  const [d, def] = await Promise.all([api("/datasets"), api("/datasets/defaults")]);
  show(`<h1>Datasets</h1><p class="sub">Built from teacher-model demonstrations, checked by Cinema Validator, with one repair attempt. The evaluation split is assigned by seed: all variants of a seed belong to exactly one split.</p>
  ${d.datasets.length ? `<table><thead><tr><th>Dataset</th><th>Name</th><th>Status</th><th class="num">Training</th><th class="num">Evaluation</th><th class="num">Rejected</th><th>Created (UTC)</th></tr></thead><tbody>${d.datasets.map((x) => `<tr><td><a class="mono" href="#/datasets/${esc(x.id)}">${esc(x.id)}</a></td><td>${esc(x.name)}</td><td>${badge(x.status)}</td><td class="num">${fmt(x.stats.train)}</td><td class="num">${fmt(x.stats.eval)}</td><td class="num">${fmt(x.stats.rejects)}</td><td class="mono">${esc(x.created)}</td></tr>`).join("")}</tbody></table>` : `<p class="muted">No datasets.</p>`}
  <h2>New dataset</h2>
  <div class="card"><p class="muted">Quotas are the number of seeds per generator. Each C01 seed additionally yields up to four user-level variants.</p>
  <textarea id="params" aria-label="Build parameters" spellcheck="false">${esc(JSON.stringify(def, null, 2))}</textarea>
  <div class="row" style="margin-top:14px"><button id="go" class="go">Start build</button><span id="msg" class="muted"></span></div></div>`);
  $("#go").onclick = async () => { try { const r = await post("/datasets", JSON.parse($("#params").value)); location.hash = "#/jobs/" + r.job_id; } catch (e) { $("#msg").innerHTML = `<span class="err">${esc(e.message)}</span>`; } };
};

pages.dataset = async (id, args) => {
  const q = new URLSearchParams(args || "");
  const d = await api("/datasets/" + id);
  const live = d.live || {};
  const off = +(q.get("offset") || 0);
  const s = await api(`/datasets/${id}/samples?limit=10&offset=${off}` + (q.get("task") ? `&task=${q.get("task")}` : "") + (q.get("split") ? `&split=${q.get("split")}` : ""));
  const by = live.by_task || {};
  const tasks = Object.keys(by).sort();
  show(`<h1>Dataset <span class="mono">${esc(id)}</span></h1><p class="sub">${esc(d.dataset.name)} · ${badge(d.dataset.status)} · ${fmt(live.train)} training · ${fmt(live.eval)} evaluation · ${fmt(live.rejects)} rejected</p>
  <div class="grid2"><div><h2>By task</h2><table><thead><tr><th>Task</th><th class="num">Training</th><th class="num">Evaluation</th><th>C01 levels</th></tr></thead><tbody>${tasks.map((t) => `<tr><td><a href="#/datasets/${esc(id)}?task=${esc(t)}">${esc(t)}</a></td><td class="num">${fmt(by[t].train)}</td><td class="num">${fmt(by[t].eval)}</td><td class="muted">${Object.entries(by[t]).filter(([k]) => k.startsWith("level:")).map(([k, v]) => `${k.slice(6)} ${v}`).join(" · ")}</td></tr>`).join("")}</tbody></table></div>
  <div><h2>Build statistics</h2><table><thead><tr><th>Generator</th><th class="num">Completed</th><th class="num">Samples</th><th class="num">Repaired</th><th class="num">Rejected</th><th class="num">Errors</th></tr></thead><tbody>${Object.entries(live.build || {}).map(([g, v]) => `<tr><td>${esc(g)}</td><td class="num">${fmt(v.specs_done)}</td><td class="num">${fmt(v.samples)}</td><td class="num">${fmt(v.repaired)}</td><td class="num">${fmt(v.rejected)}</td><td class="num">${fmt(v.errors)}</td></tr>`).join("")}</tbody></table></div></div>
  <h2>Samples${q.get("task") ? `: ${esc(q.get("task"))}` : ""}</h2><p class="muted">${fmt(s.total)} samples</p>
  ${s.samples.map((x) => `<div class="card" style="margin-bottom:12px"><div><span class="mono">${esc(x.id)}</span> · ${esc(x.task)} · ${esc(x.split)} · ${esc(x.level)}${x.meta?.repaired ? " · Repaired" : ""}</div>
    <details><summary>Input</summary><pre>${esc(JSON.stringify(x.input, null, 2))}</pre></details>
    <details><summary>Output</summary><pre>${esc(JSON.stringify(x.output, null, 2))}</pre></details>
    ${x.meta?.rendered ? `<details><summary>Rendered H3 text</summary><pre>${esc(x.meta.rendered)}</pre></details>` : ""}
    ${x.meta?.resolved ? `<details><summary>Deterministic resolution</summary><pre>${esc(JSON.stringify(x.meta.resolved, null, 2))}</pre></details>` : ""}</div>`).join("")}
  <div class="pager">${off > 0 ? `<a href="#/datasets/${esc(id)}?${q.get("task") ? "task=" + esc(q.get("task")) + "&" : ""}offset=${off - 10}">Previous page</a>` : ""} ${off + 10 < s.total ? `<a href="#/datasets/${esc(id)}?${q.get("task") ? "task=" + esc(q.get("task")) + "&" : ""}offset=${off + 10}">Next page</a>` : ""}</div>`);
};

pages.runs = async () => {
  const [r, d] = await Promise.all([api("/runs"), api("/datasets")]);
  const ready = d.datasets.filter((x) => x.status === "ready" || x.status === "partial");
  const def = { name: "cinema9b-v0.1", dataset_id: ready[0]?.id || "", gpus: 4, min_gpus: 1, epochs: 2, lr: 1e-4, lora_r: 64, lora_alpha: 128, lora_dropout: 0.05, max_len: 20480, micro_tokens: 24576, global_batch: 32, warmup_ratio: 0.03, eval_every: 100, seed: 42 };
  show(`<h1>Training</h1><p class="sub">Base model Qwen3.5-9B with the vision encoder frozen. LoRA supervised fine-tuning is applied to the linear layers of the language model, and the loss is computed on assistant responses only.</p>
  ${jobsTable(r.runs)}
  <h2>New training run</h2><div class="card"><textarea id="params" aria-label="Training parameters" spellcheck="false">${esc(JSON.stringify(def, null, 2))}</textarea><div class="row" style="margin-top:14px"><button id="go" class="go">Start training</button><span id="msg" class="muted"></span></div></div>`);
  $("#go").onclick = async () => { try { const x = await post("/runs", JSON.parse($("#params").value)); location.hash = "#/jobs/" + x.job_id; } catch (e) { $("#msg").innerHTML = `<span class="err">${esc(e.message)}</span>`; } };
  every(15000, pages.runs);
};

pages.evals = async () => {
  const [e, d, r] = await Promise.all([api("/evals"), api("/datasets"), api("/runs")]);
  const done = r.runs.filter((x) => x.status === "succeeded");
  const def = { name: "v0.1-vs-base", dataset_id: d.datasets[0]?.id || "", models: ["base", ...(done[0] ? [done[0].id] : [])], per_task: 24, policy: "production", max_new_tokens: 12288, batch_tokens: 196608, gpus: 4 };
  let html = `<h1>Evaluation</h1><p class="sub">Outputs are generated on the held-out evaluation split and scored with Cinema Validator: JSON validity rate, validator pass rate and errors per output. For C11, agreement with the teacher's selection is also reported.</p>`;
  for (const ev of e.evals) {
    const models = Object.keys(ev.report.models || {});
    const tasks = [...new Set(models.flatMap((m) => Object.keys(ev.report.models[m])))].sort((a, b) => (a === "ALL" ? -1 : b === "ALL" ? 1 : a.localeCompare(b)));
    html += `<h2>${esc(ev.id)} · ${esc(ev.model)}</h2><table><thead><tr><th>Task</th>${models.map((m) => `<th class="num">${esc(m)} samples</th><th class="num">${esc(m)} JSON valid</th><th class="num">${esc(m)} validator pass</th><th class="num">${esc(m)} errors per output</th>`).join("")}</tr></thead><tbody>
    ${tasks.map((t) => `<tr><td>${esc(t)}</td>${models.map((m) => { const x = ev.report.models[m][t] || {}; return `<td class="num">${fmt(x.n)}</td><td class="num">${pct(x.json_valid)}</td><td class="num">${pct(x.validator_pass)}</td><td class="num">${fmt(x.errors_per_output, 2)}</td>`; }).join("")}</tr>`).join("")}</tbody></table>`;
  }
  html += `<h2>Evaluation jobs</h2>${jobsTable(e.jobs)}<h2>New evaluation</h2><div class="card"><textarea id="params" aria-label="Evaluation parameters" spellcheck="false">${esc(JSON.stringify(def, null, 2))}</textarea><div class="row" style="margin-top:14px"><button id="go" class="go">Start evaluation</button><span id="msg" class="muted"></span></div></div>`;
  show(html);
  $("#go").onclick = async () => { try { const x = await post("/evals", JSON.parse($("#params").value)); location.hash = "#/jobs/" + x.job_id; } catch (er) { $("#msg").innerHTML = `<span class="err">${esc(er.message)}</span>`; } };
};

pages.jobs = async () => {
  const j = await api("/jobs?limit=200");
  show(`<h1>Jobs</h1><p class="sub">Dataset builds run inside the service process and can be resumed after an interruption. Training and evaluation run as separate process groups; cancelling a job signals only its own process group.</p>${jobsTable(j.jobs)}`);
  every(10000, pages.jobs);
};

pages.job = async (id) => {
  const render = async () => {
    const { job: j } = await api("/jobs/" + id);
    const p = j.progress || {};
    let body = "";
    if (j.kind === "dataset_build" && p.by_generator) {
      body += `<h2>Generator progress</h2><table><thead><tr><th>Generator</th><th class="num">Completed</th><th class="num">Samples</th><th class="num">Repaired</th><th class="num">Rejected</th><th class="num">C01 variants dropped</th><th class="num">Errors</th></tr></thead><tbody>${Object.entries(p.by_generator).map(([g, v]) => `<tr><td>${esc(g)}</td><td class="num">${fmt(v.specs_done)}</td><td class="num">${fmt(v.samples)}</td><td class="num">${fmt(v.repaired)}</td><td class="num">${fmt(v.rejected)}</td><td class="num">${fmt(v.variant_dropped)}</td><td class="num">${fmt(v.errors)}</td></tr>`).join("")}</tbody></table>`;
      const t = p.teacher || {};
      body += `<p class="muted">${fmt(t.calls)} teacher calls, ${fmt(t.failures)} failed; ${fmt(t.prompt_tokens)} input tokens and ${fmt(t.completion_tokens)} output tokens (${fmt(t.reasoning_tokens)} for reasoning).</p>`;
      if (j.params?.dataset_id) body += `<p><a href="#/datasets/${esc(j.params.dataset_id)}">View dataset</a></p>`;
    }
    if (j.kind === "train" || j.kind === "eval") body += `<h2>${j.kind === "train" ? "Loss curve" : "Generation progress"}</h2><div id="chart" class="card"></div><h2>Log</h2><pre id="log"></pre>`;
    if (j.kind === "registry_build" && j.status === "succeeded") body += `<h2>Statistics</h2><pre>${esc(JSON.stringify(p, null, 2))}</pre>`;
    show(`<h1>${esc(KIND[j.kind] || j.kind)} <span class="mono">${esc(j.id)}</span></h1>
    <p class="sub">${esc(j.name)} · ${badge(j.status)} · Created ${esc(j.created)} · Started ${esc(j.started || "—")} · Finished ${esc(j.finished || "—")}${j.gpus ? ` · GPUs ${esc(j.gpus)}` : ""}${j.pgid ? ` · Process group ${j.pgid}` : ""}</p>
    ${j.error ? `<p class="err">${esc(j.error)}</p>` : ""}
    <div class="row">${["running", "waiting", "queued"].includes(j.status) ? `<button class="ghost" id="cancel">Cancel job</button>` : ""}${j.kind === "dataset_build" && ["failed", "cancelled", "interrupted"].includes(j.status) ? `<button id="resume" class="go">Resume</button>` : ""}</div>
    ${body}<details><summary>Parameters</summary><pre>${esc(JSON.stringify(j.params, null, 2))}</pre></details>`);
    $("#cancel") && ($("#cancel").onclick = async () => {
      if (!confirm(`Cancel job ${j.id}? The job will be stopped.` + (j.kind === "dataset_build" ? " A cancelled dataset build can be resumed later." : ""))) return;
      await post(`/jobs/${id}/cancel`); render();
    });
    $("#resume") && ($("#resume").onclick = async () => { await post(`/jobs/${id}/resume`); render(); });
    if (j.kind === "train" || j.kind === "eval") {
      const [m, l] = await Promise.all([api(`/jobs/${id}/metrics`), api(`/jobs/${id}/log?bytes=24000`)]);
      if (j.kind === "train") {
        lineChart($("#chart"), [
          { name: "Training loss", label: "Training", color: "var(--s1)", points: smooth(m.train.map((x) => [x.step, x.loss])) },
          { name: "Evaluation loss", label: "Evaluation", color: "var(--s2)", points: m.eval.map((x) => [x.step, x.loss]) },
        ]);
        const last = m.train[m.train.length - 1];
        if (last) $("#chart").insertAdjacentHTML("beforeend", `<p class="muted" style="margin:12px 0 0">Step ${fmt(last.step)} / ${fmt(last.total_steps)} · Epoch ${fmt(last.epoch, 2)} · Learning rate ${Number(last.lr).toExponential(2)} · ${fmt(last.tokens_per_sec)} tokens/s · Peak memory ${fmt(last.mem_gib, 1)} GiB</p>`);
      } else {
        const pr = m.train.map((x) => [x.step, x.done]);
        lineChart($("#chart"), [{ name: "Generated", color: "var(--s1)", points: pr }], { yLabel: "Outputs" });
      }
      $("#log").textContent = l.log;
      $("#log").scrollTop = 1e9;
    }
  };
  await render();
  every(10000, render);
};

function smooth(pts, k = 0.9) {
  if (pts.length < 50) return pts;
  let s = null;
  return pts.map(([x, y]) => { s = s === null ? y : k * s + (1 - k) * y; return [x, s]; });
}

pages.playground = async () => {
  const sample = { task: "C11", input: {}, output: { base_model: "", task_mode: "", loras: [], rationale: "" } };
  show(`<h1>Validate and render</h1><p class="sub">Run Cinema Validator on any Cinema-9B output, or render an H3PromptSchema object as the six-section MiniMax H3 text.</p>
  <div class="grid2"><div class="card"><h2>Validate</h2><textarea id="vin" aria-label="Validation request" spellcheck="false">${esc(JSON.stringify(sample, null, 2))}</textarea><div class="row" style="margin-top:14px"><button id="vgo">Validate</button></div><pre id="vout"></pre></div>
  <div class="card"><h2>H3 rendering</h2><textarea id="hin" aria-label="Rendering request" spellcheck="false">{"output": {}}</textarea><div class="row" style="margin-top:14px"><button id="hgo">Render</button></div><pre id="hout"></pre></div></div>`);
  $("#vgo").onclick = async () => { try { const r = await post("/validate", JSON.parse($("#vin").value)); $("#vout").textContent = JSON.stringify(r.report, null, 2); } catch (e) { $("#vout").textContent = e.message; } };
  $("#hgo").onclick = async () => { try { const r = await post("/compile/h3", JSON.parse($("#hin").value)); $("#hout").textContent = r.text; } catch (e) { $("#hout").textContent = e.message; } };
};

// ---------------------------------------------------------------- model test

// One page-level state object; the page keeps it while the hash stays on #/test.
const T = { run: null, since: 0, ticks: [], text: "", last: {}, reference: null, sample: null, families: [], status: null, tick: 0, busy: false };
const SERVER_STATE = { stopped: "Not loaded", starting: "Starting", loading: "Loading the model", ready: "Ready", failed: "Failed" };
const LEVELS = ["novice", "creator", "director", "technical", "brief"];

function ago(sec) {
  if (sec === null || sec === undefined) return "—";
  const s = Math.max(0, Math.round(sec));
  return s < 90 ? `${s} s` : `${Math.round(s / 60)} min`;
}

function testTile(k, v, d = "", mono = false) {
  return `<div class="card tile"><div class="k">${esc(k)}</div><div class="v${mono ? " mono" : ""}">${v}</div><div class="d">${d}</div></div>`;
}

pages.test = async () => {
  const [st, ds, fam] = await Promise.all([api("/test"), api("/datasets"), api("/families")]);
  T.families = fam.families || [];
  T.status = st;
  const sets = ds.datasets.filter((x) => x.status === "ready" && x.stats.eval > 0);
  const models = st.models;
  const firstAdapter = models.find((m) => m.kind === "adapter") || models[0];
  const tasks = ["C01", "C02", "C03", "C04", "C05", "C06", "C07", "C08", "C09", "C10", "C11", "C12"];
  show(`<h1>Model test</h1><p class="sub">Run Cinema-9B on a request, check the output against the task protocol with Cinema Validator, and measure inference speed. The test server holds the base model on one permitted GPU, attaches the selected adapter on demand, serves one request at a time and exits after ${fmt(st.config.idle_minutes)} minutes without requests. It uses a card only when every process on it belongs to Forge.</p>
  <div class="tiles" id="tsrv"></div>
  <div class="row"><button class="ghost" id="tload">Load the test server</button><button class="ghost" id="tunload">Unload</button><span class="muted" id="tsrvmsg"></span></div>
  <div class="grid2">
    <div class="card"><h2>Request</h2>
      <div class="row">
        <label>Model<select id="tmodel">${models.map((m) => `<option value="${esc(m.id)}"${m.id === firstAdapter.id ? " selected" : ""}>${esc(m.label)}</option>`).join("")}</select></label>
        <label>Task<select id="ttask">${tasks.map((t) => `<option${t === "C01" ? " selected" : ""}>${t}</option>`).join("")}</select></label>
        <label>Source<select id="tsrc"><option value="sample">Held-out sample</option><option value="compose">Compose a C01 request</option><option value="json">Edit the input JSON</option></select></label>
      </div>
      <div id="tsample">
        <div class="row">
          <label>Dataset<select id="tds">${sets.map((x) => `<option value="${esc(x.id)}">${esc(x.name)} · ${esc(x.id)}</option>`).join("")}</select></label>
          <label>Generator<select id="tgen"><option value="">All</option></select></label>
          <label>User level<select id="tlvl"><option value="">All</option>${LEVELS.map((l) => `<option>${l}</option>`).join("")}</select></label>
        </div>
        <div class="row"><button class="ghost" id="tprev">Previous</button><button class="ghost" id="tnext">Next</button><button class="ghost" id="trand">Random</button><span class="muted" id="tsinfo"></span></div>
      </div>
      <div id="tcompose" style="display:none">
        <div class="row">
          <label>Target family<select id="cfam">${T.families.filter((f) => f.modes && f.modes.length).map((f) => `<option value="${esc(f.family)}"${f.family === "minimax-h3" ? " selected" : ""}>${esc(f.display_name)}</option>`).join("")}</select></label>
          <label>Mode<select id="cmode"></select></label>
          <label>Output format<select id="cfmt"><option value="text">Text prompt</option><option value="json">JSON fields</option></select></label>
          <label>User level<select id="clvl">${LEVELS.slice(0, 4).map((l) => `<option>${l}</option>`).join("")}</select></label>
        </div>
        <div class="row">
          <label>Aspect ratio<select id="car"></select></label>
          <label id="cdurl">Duration (s)<input id="cdur" type="number" min="1" step="1" value="8" style="width:110px"></label>
          <label id="cresl">Resolution<select id="cres"></select></label>
        </div>
        <label>Request text<textarea id="creq" style="min-height:120px;font-family:var(--text);font-size:16px" placeholder="Describe the shot in plain words."></textarea></label>
        <label style="margin-top:12px">Reference pictures, one per row as kind: description, in picture order<textarea id="cref" style="min-height:90px;font-family:var(--text);font-size:16px" placeholder="character: A 30-year-old delivery rider in a yellow rain jacket and black helmet.&#10;location: A narrow street at night, wet asphalt, a pink neon sign above a noodle shop."></textarea></label>
        <p class="muted" id="crefhint" style="margin:6px 0 0"></p>
        <label style="margin-top:12px">Dialogue, one line per row as Speaker: line (optional)<textarea id="cdlg" style="min-height:70px;font-family:var(--text);font-size:16px"></textarea></label>
        <div class="row" style="margin-top:12px"><button class="ghost" id="cbuild">Build the input</button><span class="muted">The family card is added from the registry when the input omits it.</span></div>
      </div>
      <details open><summary>Input JSON</summary><textarea id="tin" aria-label="Input JSON" spellcheck="false" style="min-height:240px">{}</textarea></details>
      <div class="row" style="margin-top:14px">
        <label>Maximum new tokens<input id="tmax" type="number" min="16" max="16384" step="256" value="8192" style="width:150px"></label>
        <label>Decoding<select id="tdec"><option value="greedy">Greedy</option><option value="sample">Sampling</option></select></label>
        <label>Temperature<input id="ttemp" type="number" min="0" max="2" step="0.05" value="0.7" style="width:110px"></label>
        <label>Top-p<input id="ttopp" type="number" min="0" max="1" step="0.05" value="0.8" style="width:110px"></label>
        <label>Seed<input id="tseed" type="number" value="0" style="width:110px"></label>
      </div>
      <div class="row"><button class="go" id="trun">Run</button><button class="ghost" id="tstop" disabled>Stop</button><span id="tmsg"></span></div>
    </div>
    <div class="card"><h2>Live</h2>
      <div class="tiles" id="tlive"></div>
      <div id="tchart"></div>
      <h3 class="muted" style="font-size:15px;margin:16px 0 4px">Output stream</h3>
      <pre id="tstream" style="max-height:420px"></pre>
    </div>
  </div>
  <h2>Structured check</h2><div id="tcheck"><p class="muted">Run a test to check its output.</p></div>
  <h2>Throughput</h2><div class="tiles" id="tthr"></div><div class="grid2"><div id="ttpmout"></div><div id="ttpmin"></div></div>
  <h2>Recent tests</h2><div id="thist"></div>`);

  // Source panes.
  const src = $("#tsrc");
  const showSrc = () => { $("#tsample").style.display = src.value === "sample" ? "" : "none"; $("#tcompose").style.display = src.value === "compose" ? "" : "none"; if (src.value === "compose") $("#ttask").value = "C01"; };
  src.onchange = showSrc;
  let idx = 0;
  const loadSample = async (i) => {
    if (!$("#tds").value) { $("#tsinfo").textContent = "No dataset with an evaluation split."; return; }
    const q = new URLSearchParams({ dataset: $("#tds").value, task: $("#ttask").value, generator: $("#tgen").value, level: $("#tlvl").value, index: String(Math.max(0, i)) });
    $("#tsinfo").textContent = "Loading the evaluation split…";
    const r = await api("/test/samples?" + q);
    const gens = Object.entries(r.generators || {});
    const keep = $("#tgen").value;
    $("#tgen").innerHTML = `<option value="">All</option>` + gens.map(([g, n]) => `<option value="${esc(g)}"${g === keep ? " selected" : ""}>${esc(g)} (${fmt(n)})</option>`).join("");
    if (!r.sample) { $("#tsinfo").textContent = "No held-out sample matches."; T.reference = null; T.sample = null; return; }
    idx = r.index;
    T.sample = r.sample; T.reference = r.sample.output;
    $("#tin").value = JSON.stringify(r.sample.input, null, 2);
    $("#tsinfo").innerHTML = `Sample ${fmt(r.index + 1)} of ${fmt(r.total)} · <span class="mono">${esc(r.sample.id)}</span>${r.sample.level ? ` · ${esc(r.sample.level)}` : ""}`;
  };
  const sampleErr = (e) => { const el = $("#tsinfo"); if (el && !e.navigated) el.innerHTML = `<span class="err">${esc(e.message)}</span>`; };
  $("#tprev").onclick = () => loadSample(idx - 1).catch(sampleErr);
  $("#tnext").onclick = () => loadSample(idx + 1).catch(sampleErr);
  $("#trand").onclick = () => loadSample(Math.floor(Math.random() * 100000)).catch(sampleErr);
  for (const id of ["#tds", "#tgen", "#tlvl"]) $(id).onchange = () => { idx = 0; loadSample(0).catch(sampleErr); };
  $("#ttask").onchange = () => { if (src.value === "sample") { $("#tgen").value = ""; idx = 0; loadSample(0).catch(sampleErr); } };

  // Compose a C01 request from the family card.
  const famOf = () => T.families.find((f) => f.family === $("#cfam").value) || {};
  const fillFam = () => {
    const f = famOf(), c = f.canvas || {};
    $("#cmode").innerHTML = (f.modes || []).map((m) => `<option>${esc(m.id)}</option>`).join("");
    const ars = c.aspect_ratios || [];
    $("#car").innerHTML = ars.length ? ars.map((a) => `<option${a === "16:9" ? " selected" : ""}>${esc(a)}</option>`).join("") : `<option value="">Not applicable</option>`;
    const res = c.resolutions || [];
    $("#cres").innerHTML = res.length ? res.map((a) => `<option>${esc(a)}</option>`).join("") : `<option value="">Not applicable</option>`;
    $("#cdurl").style.display = c.duration_sec ? "" : "none";
    $("#cresl").style.display = f.modality === "image" && res.length ? "" : "none";
    if (c.duration_sec) { $("#cdur").min = c.duration_sec.min; $("#cdur").max = c.duration_sec.max; }
    const h3 = f.family === "minimax-h3";
    $("#cfmt").disabled = !h3;
    if (!h3) $("#cfmt").value = "json";
    if (h3 && [...$("#cmode").options].some((o) => o.value === "ref2va")) $("#cmode").value = "ref2va";
    refHint();
  };
  const refHint = () => {
    const m = ((famOf().modes || []).find((x) => x.id === $("#cmode").value)) || {};
    const kinds = { fl2va: "first_frame, then last_frame (optional)", ref2va: "character, location, prop or keyframe", hybrid: "first_frame, then character, location or prop" }[m.id];
    $("#crefhint").textContent = m.inputs ? `Inputs of ${m.id}: ${m.inputs.join(", ")}.${kinds ? ` Reference kinds: ${kinds}.` : ""}${m.max_refs ? ` At most ${m.max_refs} references.` : ""}` : "";
  };
  $("#cmode").onchange = refHint;
  $("#cfam").onchange = fillFam;
  fillFam();
  $("#cbuild").onclick = () => {
    const f = famOf(), c = f.canvas || {};
    const target = { family: f.family, mode: $("#cmode").value };
    if (f.family === "minimax-h3" && $("#cfmt").value === "text") target.output_format = "text";
    const constraints = {};
    if ($("#car").value) constraints.aspect_ratio = $("#car").value;
    if (c.duration_sec) constraints.duration_sec = Number($("#cdur").value);
    if (f.modality === "image" && $("#cres").value) constraints.resolution = $("#cres").value;
    if (f.family === "minimax-h3") constraints.score_in_clip = false;
    const dialogue = $("#cdlg").value.split("\n").map((l) => l.trim()).filter(Boolean).map((l) => { const m = l.match(/^([^:\uff1a]{1,40})[:\uff1a]\s*(.+)$/); return m ? { speaker: m[1].trim(), line: m[2].trim() } : { speaker: "", line: l }; });
    const references = $("#cref").value.split("\n").map((l) => l.trim()).filter(Boolean).map((l, i) => {
      const m = l.match(/^([a-z_]{3,20})\s*[:\uff1a]\s*(.+)$/i);
      return { asset_id: `ref_${i + 1}`, kind: m ? m[1].toLowerCase() : "character", description: (m ? m[2] : l).trim(), slot: `<Picture ${i + 1}>` };
    });
    const input = { user_level: $("#clvl").value, request_text: $("#creq").value.trim(), target, references, dialogue, constraints };
    $("#tin").value = JSON.stringify(input, null, 2);
    T.reference = null; T.sample = null;
    $("#ttask").value = "C01";
    $("#tmsg").innerHTML = `<span class="muted">Input built.</span>`;
  };

  $("#tload").onclick = async () => { $("#tsrvmsg").textContent = "Starting…"; try { const r = await post("/test/load"); $("#tsrvmsg").textContent = `Starting on GPU ${r.gpu}.`; } catch (e) { $("#tsrvmsg").innerHTML = `<span class="err">${esc(e.message)}</span>`; } refreshServer(); };
  $("#tunload").onclick = async () => { try { await post("/test/unload"); $("#tsrvmsg").textContent = "Unloaded."; } catch (e) { $("#tsrvmsg").innerHTML = `<span class="err">${esc(e.message)}</span>`; } refreshServer(); };
  $("#trun").onclick = startTest;
  $("#tstop").onclick = async () => { if (T.run) { try { await post(`/test/runs/${T.run}/cancel`); } catch (e) { $("#tmsg").innerHTML = `<span class="err">${esc(e.message)}</span>`; } } };

  renderServer(st);
  renderLive();
  if (st.running) attach(st.running);
  showSrc();
  loadSample(0).catch(sampleErr);
  refreshHistory();
  T.tick = 0;
  every(500, async () => {
    T.tick++;
    if (T.run) await pollRun();
    if (T.tick % 10 === 0) { await refreshServer(); await refreshHistory(); }
  });
};

async function refreshServer() {
  try { const st = await api("/test"); T.status = st; renderServer(st); } catch (e) { /* the next poll retries */ }
}

function renderServer(st) {
  const s = st.server, h = s.health || {};
  const state = s.state === "ready" && h.busy ? "running" : s.state;
  const label = state === "running" ? "Generating" : SERVER_STATE[s.state] || s.state;
  const cls = { ready: "ready", running: "running", starting: "starting", loading: "running", failed: "failed", stopped: "cancelled" }[state] || state;
  const idleLeft = h.idle_exit_seconds !== undefined ? h.idle_exit_seconds - h.idle_seconds : null;
  $("#tsrv").innerHTML = [
    testTile("Test server", `<span class="badge st-${esc(cls)}" style="font-size:20px">${esc(label)}</span>`, s.state === "failed" ? esc(h.error || "") : s.started ? `Started ${esc(s.started)}` : "Starts with the first test"),
    testTile("GPU", s.gpu !== undefined ? fmt(s.gpu) : "—", s.cap_gib ? `Memory cap ${fmt(s.cap_gib, 1)} GiB` : `Permitted cards ${esc((st.config.allowed || []).join(", "))}`),
    testTile("Model memory", h.mem_gib !== undefined && h.mem_gib !== null ? `${fmt(h.mem_gib, 1)} GiB` : "—", h.load_seconds ? `Loaded in ${fmt(h.load_seconds, 0)} s` : ""),
    testTile("Adapters attached", fmt((h.adapters || []).length), esc((h.adapters || []).join(", ").replace(/__/g, "/")) || "None"),
    testTile("Idle shutdown", s.state === "ready" ? (h.busy ? "Paused" : ago(idleLeft)) : "—", s.state === "ready" ? `${fmt(h.requests)} ${h.requests === 1 ? "request" : "requests"} served` : ""),
  ].join("");
  $("#tload").disabled = s.state !== "stopped";
  $("#tunload").disabled = s.state === "stopped" || !!st.running;
}

async function startTest() {
  let input;
  try { input = JSON.parse($("#tin").value || "{}"); } catch (e) { $("#tmsg").innerHTML = `<span class="err">The input is not valid JSON: ${esc(e.message)}</span>`; return; }
  const sampling = $("#tdec").value === "sample";
  const body = {
    model: $("#tmodel").value, task: $("#ttask").value, input,
    max_new_tokens: Number($("#tmax").value) || 8192,
    generation: sampling ? { do_sample: true, temperature: Number($("#ttemp").value), top_p: Number($("#ttopp").value), seed: Number($("#tseed").value) } : { do_sample: false },
    source: T.sample ? { kind: "sample", dataset: $("#tds").value, id: T.sample.id } : { kind: $("#tsrc").value },
  };
  try {
    const r = await post("/test/runs", body);
    $("#tmsg").innerHTML = `<span class="muted">Test <span class="mono">${esc(r.test_id)}</span></span>`;
    attach(r.test_id);
  } catch (e) { $("#tmsg").innerHTML = `<span class="err">${esc(e.message)}</span>`; }
}

function attach(id) {
  T.run = id; T.since = 0; T.ticks = []; T.text = ""; T.last = { state: "Waiting" };
  $("#tstream").textContent = "";
  $("#tcheck").innerHTML = `<p class="muted">The check runs when the output is complete.</p>`;
  $("#trun").disabled = true; $("#tstop").disabled = false;
  renderLive();
}

async function pollRun() {
  if (T.busy) return;
  T.busy = true;
  try {
    const r = await api(`/test/runs/${T.run}?since=${T.since}`);
    for (const ev of r.events) onEvent(ev);
    T.since = r.next;
    if (r.events.length) renderLive();
    if (r.finished) { T.run = null; $("#trun").disabled = false; $("#tstop").disabled = true; refreshHistory(); refreshServer(); }
  } catch (e) {
    $("#tmsg").innerHTML = `<span class="err">${esc(e.message)}</span>`;
    T.run = null; $("#trun").disabled = false; $("#tstop").disabled = true;
  } finally { T.busy = false; }
}

function onEvent(ev) {
  const L = T.last;
  switch (ev.event) {
    case "loading": L.state = ev.stage === "starting" ? "Starting the test server" : `Loading the model on GPU ${ev.gpu} (${ago(ev.elapsed)})`; break;
    case "ready": L.state = "Model ready"; L.gpu = ev.gpu; break;
    case "queued": L.state = "Queued"; break;
    case "start": L.state = "Prefill"; L.prompt_tokens = ev.prompt_tokens; L.max_new = ev.max_new_tokens; break;
    case "tick":
      L.state = "Generating"; L.tokens = ev.tokens; L.ttft = ev.ttft; L.inst = ev.inst_tps; L.decode = ev.decode_tps; L.elapsed = ev.elapsed;
      if (L.ttft) L.prefill = L.prompt_tokens / L.ttft;
      T.text += ev.text || "";
      if (ev.elapsed !== undefined) T.ticks.push([ev.elapsed, ev.inst_tps || 0, ev.decode_tps || null]);
      break;
    case "done":
      L.state = ev.finish === "cancelled" ? "Stopped" : ev.finish === "length" ? "Stopped at the token limit" : "Complete";
      Object.assign(L, { tokens: ev.completion_tokens, ttft: ev.ttft, decode: ev.decode_tps, prefill: ev.prefill_tps, elapsed: ev.seconds, prompt_tokens: ev.prompt_tokens, peak: ev.peak_mem_gib, finish: ev.finish });
      T.text = ev.text || T.text;
      break;
    case "check": renderCheck(ev); break;
    case "error": L.state = "Failed"; L.error = ev.error; break;
    case "end": if (ev.status === "cancelled" && L.state !== "Failed") L.state = "Stopped"; break;
  }
}

function renderLive() {
  const L = T.last || {};
  const st = L.state || "Idle";
  const cls = st === "Complete" ? "succeeded" : st === "Failed" ? "failed" : st === "Idle" || st.startsWith("Stopped") ? "cancelled" : "running";
  $("#tlive").innerHTML = [
    testTile("Status", `<span class="badge st-${cls}" style="font-size:18px">${esc(st)}</span>`, L.error ? `<span class="err">${esc(L.error)}</span>` : L.gpu !== undefined ? `GPU ${fmt(L.gpu)}` : ""),
    testTile("Time to first token", L.ttft ? `${fmt(L.ttft, 2)} s` : "—", L.prefill ? `Prefill ${fmt(L.prefill)} tok/s` : ""),
    testTile("Output tokens", fmt(L.tokens), L.max_new ? `Limit ${fmt(L.max_new)}` : ""),
    testTile("Speed now", L.inst !== undefined && st === "Generating" ? `${fmt(L.inst, 1)}` : "—", "Tokens per second, last second"),
    testTile("Average decode", L.decode ? `${fmt(L.decode, 1)}` : "—", "Tokens per second after the first token"),
    testTile("Prompt tokens", fmt(L.prompt_tokens), L.peak ? `Peak memory ${fmt(L.peak, 1)} GiB` : ""),
    testTile("Elapsed", L.elapsed !== undefined ? `${fmt(L.elapsed, 1)} s` : "—", L.finish ? `Finish: ${esc(L.finish)}` : ""),
  ].join("");
  const pts = T.ticks;
  lineChart($("#tchart"), [
    { name: "Speed now", label: "Now", color: "var(--s3)", points: pts.map((p) => [p[0], p[1]]) },
    { name: "Average decode", label: "Average", color: "var(--s1)", points: pts.filter((p) => p[2] !== null).map((p) => [p[0], p[2]]) },
  ], { xLabel: "Seconds since the request", yLabel: "Tokens per second", height: 230 });
  const pre = $("#tstream");
  const atEnd = pre.scrollTop + pre.clientHeight >= pre.scrollHeight - 30;
  pre.textContent = T.text;
  if (atEnd) pre.scrollTop = pre.scrollHeight;
}

function typeOf(v) { return v === null ? "null" : Array.isArray(v) ? "array" : typeof v; }
function sizeOf(v) {
  const t = typeOf(v);
  if (t === "string") return `${fmt([...v].length)} characters`;
  if (t === "array") return `${fmt(v.length)} items`;
  if (t === "object") return `${fmt(Object.keys(v).length)} fields`;
  return "";
}
function preview(v) {
  const t = typeOf(v);
  if (t === "string") return v.length > 220 ? v.slice(0, 220) + "…" : v;
  if (t === "array") {
    const objs = v.filter((x) => typeOf(x) === "object");
    if (objs.length) return `Fields: ${[...new Set(objs.flatMap((x) => Object.keys(x)))].slice(0, 12).join(", ")}`;
    const s = JSON.stringify(v); return s.length > 220 ? s.slice(0, 220) + "…" : s;
  }
  if (t === "object") return `Fields: ${Object.keys(v).slice(0, 14).join(", ")}`;
  return JSON.stringify(v);
}

function renderCheck(c) {
  const rep = c.report || { ok: false, errors: [], warnings: [] };
  const out = c.output;
  const fields = out && typeof out === "object" ? Object.keys(out) : [];
  const json = c.json_strict ? "Strict" : c.json_valid ? "Recovered" : "Invalid";
  let html = `<div class="tiles">
    ${testTile("JSON", `<span class="${c.json_strict ? "ok" : c.json_valid ? "" : "err"}">${json}</span>`, c.json_strict ? "The output is one JSON object" : c.json_valid ? "An object was extracted from surrounding text" : "No JSON object in the output")}
    ${testTile("Cinema Validator", `<span class="${rep.ok ? "ok" : "err"}">${rep.ok ? "Pass" : "Fail"}</span>`, `${fmt(rep.errors.length)} errors · ${fmt(rep.warnings.length)} warnings`)}
    ${testTile("Output fields", fmt(fields.length), `${fmt(c.output_chars)} characters`)}
  </div>`;
  if (rep.errors.length) html += `<h3 style="font-size:17px;margin:12px 0 6px">Errors</h3><ul>${rep.errors.map((e) => `<li class="err">${esc(e)}</li>`).join("")}</ul>`;
  if (rep.warnings.length) html += `<h3 style="font-size:17px;margin:12px 0 6px">Warnings</h3><ul>${rep.warnings.map((e) => `<li>${esc(e)}</li>`).join("")}</ul>`;
  if (fields.length) {
    const ref = T.reference && typeof T.reference === "object" ? T.reference : null;
    html += `<h3 style="font-size:17px;margin:18px 0 6px">Output structure</h3><table><thead><tr><th>Field</th><th>Type</th><th class="num">Size</th><th>Value</th>${ref ? "<th>Reference</th>" : ""}</tr></thead><tbody>${fields.map((k) => `<tr><td class="mono">${esc(k)}</td><td>${typeOf(out[k])}</td><td class="num">${sizeOf(out[k])}</td><td><div>${esc(preview(out[k]))}</div>${typeOf(out[k]) === "object" || typeOf(out[k]) === "array" ? `<details><summary>View</summary><pre>${esc(JSON.stringify(out[k], null, 2))}</pre></details>` : ""}</td>${ref ? `<td>${k in ref ? `<span class="muted">${typeOf(ref[k])}, ${sizeOf(ref[k]) || "value"}</span>` : `<span class="muted">Not in the reference</span>`}</td>` : ""}</tr>`).join("")}</tbody></table>`;
    if (ref) {
      const missing = Object.keys(ref).filter((k) => !(k in out));
      html += `<p class="${missing.length ? "err" : "muted"}" style="margin-top:10px">${missing.length ? `Fields of the reference output missing here: ${esc(missing.join(", "))}` : "Every field of the reference output is present."}</p>
      <details><summary>Reference output (teacher demonstration)</summary><pre>${esc(JSON.stringify(ref, null, 2))}</pre></details>`;
    }
  }
  if (c.rendered) html += `<h3 style="font-size:17px;margin:18px 0 6px">${esc(c.rendered.kind)}</h3>${c.rendered.error ? `<p class="err">${esc(c.rendered.error)}</p>` : `<pre>${esc(c.rendered.text)}</pre>`}${c.rendered.negative ? `<p class="muted">Negative prompt</p><pre>${esc(c.rendered.negative)}</pre>` : ""}`;
  if (c.resolved) html += `<h3 style="font-size:17px;margin:18px 0 6px">Resolved selection</h3><pre>${esc(JSON.stringify(c.resolved, null, 2))}</pre>`;
  if (out) html += `<details><summary>Complete output JSON</summary><pre>${esc(JSON.stringify(out, null, 2))}</pre></details>`;
  $("#tcheck").innerHTML = html;
  for (const t of $("#tcheck").querySelectorAll("table")) { const w = document.createElement("div"); w.className = "wrap"; t.replaceWith(w); w.append(t); }
}

async function refreshHistory() {
  let h;
  try { h = await api("/test/history?minutes=60"); } catch (e) { return; }
  const s = h.series, n = s.t.length;
  const recent = h.rows.filter((r) => r.decode_tps);
  const avg = recent.slice(0, 10).reduce((a, r) => a + r.decode_tps, 0) / Math.max(1, Math.min(10, recent.length));
  const hour = s.req.reduce((a, b) => a + b, 0);
  $("#tthr").innerHTML = [
    testTile("Output TPM", fmt(h.last_minute.out), "Output tokens in the last 60 s"),
    testTile("Input TPM", fmt(h.last_minute.inp), "Prompt tokens in the last 60 s"),
    testTile("Tests in the last hour", fmt(hour), `${fmt(h.last_minute.req)} in the last minute`),
    testTile("Average decode speed", recent.length ? `${fmt(avg, 1)}` : "—", recent.length ? `Tokens per second, last ${fmt(Math.min(10, recent.length))} tests` : "No completed test"),
  ].join("");
  const mins = (i) => i - (n - 1);
  lineChart($("#ttpmout"), [{ name: "Output tokens per minute", label: "Output", color: "var(--s1)", points: s.out.map((v, i) => [mins(i), v]) }], { xLabel: "Minutes before now", yLabel: "Output TPM", height: 220 });
  lineChart($("#ttpmin"), [{ name: "Prompt tokens per minute", label: "Input", color: "var(--s3)", points: s.inp.map((v, i) => [mins(i), v]) }], { xLabel: "Minutes before now", yLabel: "Input TPM", height: 220 });
  const yes = (v) => v === null || v === undefined ? "—" : v ? `<span class="ok">Yes</span>` : `<span class="err">No</span>`;
  const label = (id) => { const m = (T.status?.models || []).find((x) => x.id === id); return m ? m.label : id; };
  $("#thist").innerHTML = h.rows.length ? `<div class="wrap"><table><thead><tr><th>Test</th><th>Started (UTC)</th><th>Model</th><th>Task</th><th>Status</th><th class="num">GPU</th><th class="num">Prompt tokens</th><th class="num">Output tokens</th><th class="num">First token (s)</th><th class="num">Decode (tok/s)</th><th>Strict JSON</th><th>Validator</th><th class="num">Errors</th></tr></thead><tbody>${h.rows.map((r) => `<tr><td><button class="link mono" data-open="${esc(r.id)}">${esc(r.id)}</button></td><td class="mono">${esc(r.created)}</td><td>${esc(label(r.model))}</td><td>${esc(r.task)}</td><td>${badge(r.status)}</td><td class="num">${fmt(r.gpu)}</td><td class="num">${fmt(r.prompt_tokens)}</td><td class="num">${fmt(r.completion_tokens)}</td><td class="num">${fmt(r.ttft, 2)}</td><td class="num">${fmt(r.decode_tps, 1)}</td><td>${yes(r.json_strict)}</td><td>${r.validator_ok === null ? "—" : r.validator_ok ? `<span class="ok">Pass</span>` : `<span class="err">Fail</span>`}</td><td class="num">${fmt(r.errors)}</td></tr>`).join("")}</tbody></table></div>` : `<p class="muted">No tests yet.</p>`;
  for (const b of $("#thist").querySelectorAll("[data-open]")) b.onclick = () => openTest(b.dataset.open);
}

async function openTest(id) {
  if (T.run) return;
  const r = await api(`/test/runs/${id}`);
  const rec = r.record;
  T.ticks = [];
  if (rec) {
    T.text = rec.text || "";
    T.last = { state: rec.status === "succeeded" ? "Complete" : rec.status === "failed" ? "Failed" : "Stopped", error: rec.error, tokens: rec.completion_tokens, ttft: rec.ttft, decode: rec.decode_tps, prefill: rec.prefill_tps, elapsed: rec.seconds, prompt_tokens: rec.prompt_tokens, finish: rec.finish, gpu: rec.gpu };
    T.reference = null;
    if (rec.request) { $("#tin").value = JSON.stringify(rec.request.input, null, 2); $("#ttask").value = rec.request.task; }
    renderLive();
    if (rec.check && Object.keys(rec.check).length) renderCheck(rec.check); else $("#tcheck").innerHTML = `<p class="muted">No check was recorded for this test.</p>`;
  } else {
    T.text = ""; T.last = {};
    for (const ev of r.events) onEvent(ev);
    renderLive();
  }
  $("#tmsg").innerHTML = `<span class="muted">Showing test <span class="mono">${esc(id)}</span></span>`;
}

pages.api = async () => {
  const rows = [
    ["GET", "/api/v1/health", "Service health check (no key required)"],
    ["GET", "/api/v1/overview", "Summary of the service, registry, GPUs, jobs and teacher usage"],
    ["GET", "/api/v1/gpus", "GPU state and usage policy"],
    ["GET", "/api/v1/families", "All model family descriptions"],
    ["GET", "/api/v1/families/{id}", "One family description with its prompt dialect card and its entries"],
    ["GET", "/api/v1/registry", "Registry entries; parameters family, type, availability, status, q, offset, limit"],
    ["GET", "/api/v1/registry/entries/{id}", "One entry with its candidate view"],
    ["POST", "/api/v1/registry/build", "Rebuild the registry from the local library scan and the catalogue snapshots; returns the job ID"],
    ["GET", "/api/v1/datasets", "List of datasets"],
    ["GET", "/api/v1/datasets/defaults", "Default build parameters"],
    ["POST", "/api/v1/datasets", "Start a dataset build; body {name, quotas, effort, eval_percent, eval_min, seed, max_tokens}"],
    ["GET", "/api/v1/datasets/{id}", "Dataset statistics"],
    ["GET", "/api/v1/datasets/{id}/samples", "Samples; parameters task, split, level, offset, limit"],
    ["GET", "/api/v1/datasets/{id}/rejects", "Rejected demonstrations with their validation reports"],
    ["GET", "/api/v1/jobs", "List of jobs; parameters kind, limit"],
    ["GET", "/api/v1/jobs/{id}", "Job details and progress"],
    ["POST", "/api/v1/jobs/{id}/cancel", "Cancel a job"],
    ["POST", "/api/v1/jobs/{id}/resume", "Resume an interrupted or cancelled dataset build"],
    ["GET", "/api/v1/jobs/{id}/log", "Tail of the job log; parameter bytes"],
    ["GET", "/api/v1/jobs/{id}/metrics", "Training and evaluation metric series"],
    ["GET", "/api/v1/runs", "List of training jobs"],
    ["POST", "/api/v1/runs", "Start a training run; for the body, see the default parameters on the Training page"],
    ["GET", "/api/v1/evals", "Evaluation reports and evaluation jobs"],
    ["POST", "/api/v1/evals", "Start an evaluation; body {name, dataset_id, models, per_task, counts, policy, max_new_tokens, batch_tokens, generation, gpus, backend}; policy production (per-task caps, one retry at the cap) or fixed (max_new_tokens)"],
    ["POST", "/api/v1/validate", "Run Cinema Validator; body {task, input, output}"],
    ["POST", "/api/v1/compile/h3", "Render an H3PromptSchema object as six-section text; body {output}"],
    ["POST", "/api/v1/resolve/selection", "Resolve a C11 selection into weight, sampling and canvas values; body {selection, need}"],
    ["GET", "/api/v1/teacher/usage", "Teacher usage of the current service process"],
    ["GET", "/api/v1/test", "Model test: test server state, testable models (base, final adapters, checkpoints) and settings"],
    ["POST", "/api/v1/test/load", "Start the test server on a permitted GPU"],
    ["POST", "/api/v1/test/unload", "Stop the test server and release its GPU"],
    ["POST", "/api/v1/test/runs", "Start a test; body {model, task, input, messages, max_new_tokens, generation, source}; returns the test ID"],
    ["GET", "/api/v1/test/runs/{id}", "Events of a test (loading, start, tick, done, check, end); parameter since. A finished test returns its record"],
    ["POST", "/api/v1/test/runs/{id}/cancel", "Stop a running test"],
    ["GET", "/api/v1/test/history", "Recent tests and per-minute input and output token counts; parameter minutes"],
    ["GET", "/api/v1/test/samples", "Held-out samples for testing; parameters dataset, task, generator, level, index"],
  ];
  show(`<h1>API reference</h1><p class="sub">All endpoints return JSON. Every endpoint except the health check requires authentication, either with the header <code>Authorization: Bearer &lt;access key&gt;</code> or with the session cookie set at sign-in. Errors are returned as <code>{"error": "..."}</code> with the corresponding status code. Paths are relative to the console root, which for this console is <code>${esc(ROOT)}</code>.</p>
  <table><thead><tr><th>Method</th><th>Path</th><th>Description</th></tr></thead><tbody>${rows.map(([m, p, d]) => `<tr><td class="mono">${m}</td><td class="mono">${esc(p)}</td><td>${esc(d)}</td></tr>`).join("")}</tbody></table>
  <h2>Examples</h2><pre class="code">FORGE_URL=${esc(ROOT)}

curl -s -H "Authorization: Bearer $FORGE_KEY" "$FORGE_URL/api/v1/overview"

curl -s -X POST -H "Authorization: Bearer $FORGE_KEY" -H "Content-Type: application/json" \\
  -d '{"task":"C11","input":{...},"output":{...}}' "$FORGE_URL/api/v1/validate"</pre>`);
};

async function route() {
  clearInterval(timer);
  const my = ++NAV;
  const h = location.hash.replace(/^#\/?/, "") || "overview";
  const [path, args] = h.split("?");
  const parts = path.split("/");
  document.querySelectorAll(".nav a").forEach((a) => {
    const on = a.dataset.r === parts[0];
    a.classList.toggle("on", on);
    if (on) a.setAttribute("aria-current", "page"); else a.removeAttribute("aria-current");
  });
  try {
    if (parts[0] === "datasets" && parts[1]) await pages.dataset(parts[1], args);
    else if (parts[0] === "jobs" && parts[1]) await pages.job(parts[1]);
    else if (pages[parts[0]]) await pages[parts[0]](args);
    else await pages.overview();
  } catch (e) {
    if (e.navigated || my !== NAV) return;
    show(`<h1>Unable to load this page</h1><p class="err">${esc(e.message)}</p>`);
  }
}
window.addEventListener("hashchange", route);
route();
