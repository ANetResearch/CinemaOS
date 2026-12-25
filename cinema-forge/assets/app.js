"use strict";
// Cinema Forge console. Talks only to /api/v1 with the session cookie.

const $ = (s, el = document) => el.querySelector(s);
const view = () => $("#view");
const esc = (s) => String(s ?? "").replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" }[c]));
const fmt = (n, d = 0) => (n === null || n === undefined || Number.isNaN(n) ? "—" : Number(n).toLocaleString("zh-CN", { maximumFractionDigits: d, minimumFractionDigits: d }));
const pct = (x) => (x === null || x === undefined ? "—" : (x * 100).toFixed(1) + "%");
const STATUS = { queued: "排队中", waiting: "等待资源", starting: "启动中", running: "运行中", succeeded: "已完成", failed: "失败", cancelled: "已取消", interrupted: "已中断", building: "构建中", ready: "就绪", partial: "部分完成" };
const KIND = { dataset_build: "数据集构建", registry_build: "注册库构建", train: "训练", eval: "评测" };
const badge = (s) => `<span class="badge st-${esc(s)}">${esc(STATUS[s] || s)}</span>`;
let timer = null;

async function api(path, opt = {}) {
  const r = await fetch("/api/v1" + path, { headers: { "Content-Type": "application/json" }, credentials: "same-origin", ...opt });
  if (r.status === 401) { location.href = "/login"; throw new Error("unauthorized"); }
  const j = await r.json().catch(() => ({}));
  if (!r.ok) throw new Error(j.error || r.statusText);
  return j;
}
const post = (p, body) => api(p, { method: "POST", body: JSON.stringify(body ?? {}) });

function every(ms, fn) { clearInterval(timer); timer = setInterval(() => { if (!document.hidden) fn().catch(() => {}); }, ms); }

// ---------------------------------------------------------------- chart

// Line chart with one y-axis, hairline grid, 2px lines, direct end labels,
// a legend, and a crosshair tooltip. series: [{name, color, points:[[x,y]]}]
function lineChart(el, series, { xLabel = "步数", yLabel = "损失", height = 280 } = {}) {
  const all = series.flatMap((s) => s.points);
  if (!all.length) { el.innerHTML = `<p class="muted">尚无数据。</p>`; return; }
  const W = Math.max(480, el.clientWidth || 720), H = height, m = { l: 52, r: 96, t: 12, b: 34 };
  const xs = all.map((p) => p[0]), ys = all.map((p) => p[1]);
  const x0 = Math.min(...xs), x1 = Math.max(...xs) || 1;
  let y0 = Math.min(...ys), y1 = Math.max(...ys);
  const pad = (y1 - y0) * 0.08 || 0.1; y0 = Math.max(0, y0 - pad); y1 = y1 + pad;
  const X = (v) => m.l + ((v - x0) / (x1 - x0 || 1)) * (W - m.l - m.r);
  const Y = (v) => H - m.b - ((v - y0) / (y1 - y0 || 1)) * (H - m.t - m.b);
  const ticks = (a, b, n) => { const st = niceStep((b - a) / n); const out = []; for (let v = Math.ceil(a / st) * st; v <= b + 1e-9; v += st) out.push(+v.toFixed(10)); return out; };
  let g = "";
  for (const t of ticks(y0, y1, 5)) g += `<line x1="${m.l}" x2="${W - m.r}" y1="${Y(t)}" y2="${Y(t)}" stroke="var(--grid)" stroke-width="1"/><text x="${m.l - 8}" y="${Y(t) + 4}" text-anchor="end" font-size="11" fill="var(--ink2)">${fmtTick(t)}</text>`;
  for (const t of ticks(x0, x1, 6)) g += `<text x="${X(t)}" y="${H - m.b + 16}" text-anchor="middle" font-size="11" fill="var(--ink2)">${fmt(t)}</text>`;
  g += `<line x1="${m.l}" x2="${W - m.r}" y1="${H - m.b}" y2="${H - m.b}" stroke="var(--axis)"/>`;
  g += `<text x="${(m.l + W - m.r) / 2}" y="${H - 4}" text-anchor="middle" font-size="11" fill="var(--ink2)">${esc(xLabel)}</text>`;
  g += `<text x="12" y="${m.t + 8}" font-size="11" fill="var(--ink2)">${esc(yLabel)}</text>`;
  let lines = "", labels = [];
  for (const s of series) {
    if (!s.points.length) continue;
    const d = s.points.map((p, i) => `${i ? "L" : "M"}${X(p[0]).toFixed(1)},${Y(p[1]).toFixed(1)}`).join("");
    lines += `<path d="${d}" fill="none" stroke="${s.color}" stroke-width="2" stroke-linejoin="round" stroke-linecap="round"/>`;
    if (s.points.length < 40) lines += s.points.map((p) => `<circle cx="${X(p[0])}" cy="${Y(p[1])}" r="4" fill="${s.color}" stroke="var(--surface)" stroke-width="2"/>`).join("");
    const last = s.points[s.points.length - 1];
    labels.push({ y: Y(last[1]), x: X(last[0]), text: `${s.name} ${fmtTick(last[1])}`, color: s.color });
  }
  labels.sort((a, b) => a.y - b.y);
  for (let i = 1; i < labels.length; i++) if (labels[i].y - labels[i - 1].y < 14) labels[i].y = labels[i - 1].y + 14;
  const lab = labels.map((l) => `<text x="${W - m.r + 8}" y="${l.y + 4}" font-size="11" fill="var(--ink)">${esc(l.text)}</text>`).join("");
  el.innerHTML = `<div class="legend">${series.map((s) => `<span><i style="background:${s.color}"></i>${esc(s.name)}</span>`).join("")}</div>
    <div class="chart"><svg viewBox="0 0 ${W} ${H}" role="img" aria-label="${esc(yLabel)}曲线">${g}${lines}${lab}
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
    tip.innerHTML = `<div class="muted">${esc(xLabel)} ${fmt(px)}</div>` + rows.map((r) => `<div><i style="display:inline-block;width:8px;height:8px;border-radius:2px;background:${r.s.color};margin-right:6px"></i>${esc(r.s.name)} <b>${fmtTick(r.p[1])}</b></div>`).join("");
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
  view().innerHTML = `<h1>概览</h1><p class="sub">协议 ${esc(o.service.protocol)} · 服务版本 ${esc(o.service.version)} · 教师模型 ${esc(o.service.teacher || "未配置")}</p>
  <div class="tiles">
    <div class="card tile"><div class="k">注册库版本</div><div class="v mono" style="font-size:15px">${esc(r.version)}</div><div class="d">${fmt(r.families)} 个模型家族</div></div>
    <div class="card tile"><div class="k">本地基础模型</div><div class="v">${fmt(r.models_local)}</div></div>
    <div class="card tile"><div class="k">本地 LoRA</div><div class="v">${fmt(r.loras_local)}</div><div class="d">目录条目 ${fmt(r.loras_catalog)}</div></div>
    <div class="card tile"><div class="k">可用计算卡</div><div class="v">${fmt(o.gpus.eligible)} / ${fmt(o.gpus.allowed)}</div><div class="d">允许使用 ${fmt(o.gpus.allowed)} 张，共 ${fmt(o.gpus.total)} 张</div></div>
    <div class="card tile"><div class="k">数据集</div><div class="v">${fmt(o.datasets)}</div></div>
    <div class="card tile"><div class="k">教师调用</div><div class="v">${fmt(t.calls)}</div><div class="d">失败 ${fmt(t.failures)} · 输出 ${fmt(t.completion_tokens)} tokens</div></div>
  </div>
  <h2>最近任务</h2>${jobsTable(o.jobs)}`;
  every(15000, pages.overview);
};

function jobsTable(jobs) {
  if (!jobs.length) return `<p class="muted">暂无任务。</p>`;
  return `<table><thead><tr><th>任务</th><th>类型</th><th>名称</th><th>状态</th><th>进度</th><th>创建时间（UTC）</th><th>计算卡</th></tr></thead><tbody>${jobs.map((j) => `<tr><td><a class="mono" href="#/jobs/${esc(j.id)}">${esc(j.id)}</a></td><td>${esc(KIND[j.kind] || j.kind)}</td><td>${esc(j.name)}</td><td>${badge(j.status)}</td><td>${progressCell(j)}</td><td class="mono">${esc(j.created)}</td><td class="mono">${esc(j.gpus || "—")}</td></tr>`).join("")}</tbody></table>`;
}

function progressCell(j) {
  const p = j.progress || {};
  if (j.kind === "dataset_build" && p.specs_total) { const f = p.specs_done / p.specs_total; return `<div class="bar" title="${fmt(p.specs_done)} / ${fmt(p.specs_total)}"><i style="width:${(f * 100).toFixed(1)}%"></i></div><span class="muted">${fmt(p.specs_done)} / ${fmt(p.specs_total)}</span>`; }
  if (j.kind === "train" && p.train) { const t = p.train; const f = t.total_steps ? t.step / t.total_steps : 0; return `<div class="bar"><i style="width:${(f * 100).toFixed(1)}%"></i></div><span class="muted">步 ${fmt(t.step)} / ${fmt(t.total_steps)} · 损失 ${fmtTick(t.loss)}</span>`; }
  if (p.waiting) return `<span class="muted">等待可用计算卡</span>`;
  return "—";
}

pages.gpus = async () => {
  const g = await api("/gpus");
  const p = g.policy;
  view().innerHTML = `<h1>计算资源</h1><p class="sub">只使用允许列表中的计算卡；空闲显存不少于 ${fmt(p.min_free_gib)} GiB 且利用率不高于 ${fmt(p.max_util)}% 时才视为可用；为其他使用方保留 ${fmt(p.headroom_gib)} GiB 显存；不抢占、不终止任何已有进程。</p>
  <table><thead><tr><th>编号</th><th>型号</th><th class="num">已用显存（GiB）</th><th class="num">总显存（GiB）</th><th class="num">利用率</th><th class="num">进程数</th><th>允许使用</th><th>当前可用</th></tr></thead><tbody>
  ${g.gpus.map((x) => `<tr><td class="mono">${x.index}</td><td>${esc(x.name)}</td><td class="num">${fmt(x.mem_used_mib / 1024, 1)}</td><td class="num">${fmt(x.mem_total_mib / 1024, 1)}</td><td class="num">${x.util}%</td><td class="num">${x.processes}</td><td>${x.allowed ? "是" : "否"}</td><td>${x.eligible ? `<span class="ok">是</span>` : x.reserved_by ? `占用：${esc(x.reserved_by)}` : "否"}</td></tr>`).join("")}</tbody></table>`;
  every(10000, pages.gpus);
};

pages.registry = async (args) => {
  const q = new URLSearchParams(args || "");
  const [fams, res] = await Promise.all([api("/families"), api("/registry?" + q.toString())]);
  const off = +(q.get("offset") || 0);
  const sel = (name, opts) => `<select name="${name}"><option value="">全部</option>${opts.map(([v, t]) => `<option value="${esc(v)}" ${q.get(name) === v ? "selected" : ""}>${esc(t)}</option>`).join("")}</select>`;
  view().innerHTML = `<h1>模型注册库</h1><p class="sub">版本 <span class="mono">${esc(res.version)}</span>。本地条目可直接执行；目录条目只有元数据，在规划中只能被拒绝或列为待获取。</p>
  <form class="row" id="rf">
    <label>模型家族${sel("family", fams.families.map((f) => [f.family, f.display_name]))}</label>
    <label>类型${sel("type", [["model", "基础模型"], ["lora", "LoRA"]])}</label>
    <label>可用性${sel("availability", [["local", "本地"], ["catalog", "目录"]])}</label>
    <label>状态${sel("status", [["screened", "已筛选"], ["profiled", "已画像"], ["excluded", "已排除"]])}</label>
    <label>名称<input name="q" value="${esc(q.get("q") || "")}"></label>
    <button>筛选</button>
    <button type="button" class="ghost" id="rb">重建注册库</button>
  </form>
  <p class="muted">共 ${fmt(res.total)} 条</p>
  <table><thead><tr><th>条目</th><th>类型</th><th>家族</th><th>任务</th><th>功能类别</th><th>权重范围</th><th>可用性</th><th>许可</th><th>状态</th></tr></thead><tbody>
  ${res.entries.map((e) => `<tr><td><div>${esc(e.display_name)}</div><div class="mono muted">${esc(e.id)}</div></td><td>${e.type === "model" ? "基础模型" : "LoRA"}</td><td>${esc(e.base_family)}${e.variant ? `<div class="muted">${esc(e.variant)}</div>` : ""}</td><td>${esc((e.compatible_tasks || []).join(", "))}</td><td>${esc((e.function_classes || []).join(", "))}${e.experts ? `<div class="muted">${esc(e.experts)}</div>` : ""}</td><td class="mono">${e.weight_range ? `${e.weight_range.min}–${e.weight_range.max}（${e.weight_range.recommended}）` : "—"}</td><td>${e.availability === "local" ? "本地" : "目录"}</td><td>${esc(e.license?.class || "unknown")}</td><td>${esc(e.status)}</td></tr>`).join("")}</tbody></table>
  <div class="pager">${off > 0 ? `<button class="ghost" id="prev">上一页</button>` : ""}${off + 100 < res.total ? `<button class="ghost" id="next">下一页</button>` : ""}</div>`;
  const go = (o) => { const f = new FormData($("#rf")); const p = new URLSearchParams(); for (const [k, v] of f) if (v) p.set(k, v); if (o) p.set("offset", o); location.hash = "#/registry?" + p.toString(); };
  $("#rf").onsubmit = (e) => { e.preventDefault(); go(0); };
  $("#prev") && ($("#prev").onclick = () => go(Math.max(0, off - 100)));
  $("#next") && ($("#next").onclick = () => go(off + 100));
  $("#rb").onclick = async () => { const r = await post("/registry/build"); location.hash = "#/jobs/" + r.job_id; };
};

pages.datasets = async () => {
  const [d, def] = await Promise.all([api("/datasets"), api("/datasets/defaults")]);
  view().innerHTML = `<h1>数据集</h1><p class="sub">由教师模型示范、Cinema Validator 校验与一次修复构建。评测集按种子划分，同一种子的所有变体只属于一个划分。</p>
  ${d.datasets.length ? `<table><thead><tr><th>数据集</th><th>名称</th><th>状态</th><th class="num">训练</th><th class="num">评测</th><th class="num">拒绝</th><th>创建时间（UTC）</th></tr></thead><tbody>${d.datasets.map((x) => `<tr><td><a class="mono" href="#/datasets/${esc(x.id)}">${esc(x.id)}</a></td><td>${esc(x.name)}</td><td>${badge(x.status)}</td><td class="num">${fmt(x.stats.train)}</td><td class="num">${fmt(x.stats.eval)}</td><td class="num">${fmt(x.stats.rejects)}</td><td class="mono">${esc(x.created)}</td></tr>`).join("")}</tbody></table>` : `<p class="muted">尚无数据集。</p>`}
  <h2>新建数据集</h2>
  <div class="card"><p class="muted">配额为每个生成器的种子数。C01 每个种子另外产生最多四个用户层级的变体。</p>
  <textarea id="params">${esc(JSON.stringify(def, null, 2))}</textarea>
  <div class="row" style="margin-top:10px"><button id="go">开始构建</button><span id="msg" class="muted"></span></div></div>`;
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
  view().innerHTML = `<h1>数据集 <span class="mono">${esc(id)}</span></h1><p class="sub">${esc(d.dataset.name)} · ${badge(d.dataset.status)} · 训练 ${fmt(live.train)} 条 · 评测 ${fmt(live.eval)} 条 · 拒绝 ${fmt(live.rejects)} 条</p>
  <div class="grid2"><div><h2>按任务</h2><table><thead><tr><th>任务</th><th class="num">训练</th><th class="num">评测</th><th>C01 层级</th></tr></thead><tbody>${tasks.map((t) => `<tr><td><a href="#/datasets/${esc(id)}?task=${esc(t)}">${esc(t)}</a></td><td class="num">${fmt(by[t].train)}</td><td class="num">${fmt(by[t].eval)}</td><td class="muted">${Object.entries(by[t]).filter(([k]) => k.startsWith("level:")).map(([k, v]) => `${k.slice(6)} ${v}`).join(" · ")}</td></tr>`).join("")}</tbody></table></div>
  <div><h2>构建统计</h2><table><thead><tr><th>生成器</th><th class="num">完成</th><th class="num">样本</th><th class="num">修复</th><th class="num">拒绝</th><th class="num">错误</th></tr></thead><tbody>${Object.entries(live.build || {}).map(([g, v]) => `<tr><td>${esc(g)}</td><td class="num">${fmt(v.specs_done)}</td><td class="num">${fmt(v.samples)}</td><td class="num">${fmt(v.repaired)}</td><td class="num">${fmt(v.rejected)}</td><td class="num">${fmt(v.errors)}</td></tr>`).join("")}</tbody></table></div></div>
  <h2>样本${q.get("task") ? `：${esc(q.get("task"))}` : ""}</h2><p class="muted">共 ${fmt(s.total)} 条</p>
  ${s.samples.map((x) => `<div class="card" style="margin-bottom:10px"><div><span class="mono">${esc(x.id)}</span> · ${esc(x.task)} · ${esc(x.split)} · ${esc(x.level)}${x.meta?.repaired ? " · 已修复" : ""}</div>
    <details><summary>输入</summary><pre>${esc(JSON.stringify(x.input, null, 2))}</pre></details>
    <details><summary>输出</summary><pre>${esc(JSON.stringify(x.output, null, 2))}</pre></details>
    ${x.meta?.rendered ? `<details><summary>H3 渲染文本</summary><pre>${esc(x.meta.rendered)}</pre></details>` : ""}
    ${x.meta?.resolved ? `<details><summary>确定性解析结果</summary><pre>${esc(JSON.stringify(x.meta.resolved, null, 2))}</pre></details>` : ""}</div>`).join("")}
  <div class="pager">${off > 0 ? `<a href="#/datasets/${esc(id)}?${q.get("task") ? "task=" + esc(q.get("task")) + "&" : ""}offset=${off - 10}">上一页</a>` : ""} ${off + 10 < s.total ? `<a href="#/datasets/${esc(id)}?${q.get("task") ? "task=" + esc(q.get("task")) + "&" : ""}offset=${off + 10}">下一页</a>` : ""}</div>`;
};

pages.runs = async () => {
  const [r, d] = await Promise.all([api("/runs"), api("/datasets")]);
  const ready = d.datasets.filter((x) => x.status === "ready" || x.status === "partial");
  const def = { name: "cinema9b-v0.1", dataset_id: ready[0]?.id || "", gpus: 4, min_gpus: 1, epochs: 2, lr: 1e-4, lora_r: 64, lora_alpha: 128, lora_dropout: 0.05, max_len: 20480, micro_tokens: 24576, global_batch: 32, warmup_ratio: 0.03, eval_every: 100, seed: 42 };
  view().innerHTML = `<h1>训练</h1><p class="sub">基座 Qwen3.5-9B，冻结视觉编码器，对语言模型线性层做 LoRA 监督微调；只对助手回复计算损失。</p>
  ${jobsTable(r.runs)}
  <h2>新建训练</h2><div class="card"><textarea id="params">${esc(JSON.stringify(def, null, 2))}</textarea><div class="row" style="margin-top:10px"><button id="go">开始训练</button><span id="msg" class="muted"></span></div></div>`;
  $("#go").onclick = async () => { try { const x = await post("/runs", JSON.parse($("#params").value)); location.hash = "#/jobs/" + x.job_id; } catch (e) { $("#msg").innerHTML = `<span class="err">${esc(e.message)}</span>`; } };
  every(15000, pages.runs);
};

pages.evals = async () => {
  const [e, d, r] = await Promise.all([api("/evals"), api("/datasets"), api("/runs")]);
  const done = r.runs.filter((x) => x.status === "succeeded");
  const def = { name: "v0.1-vs-base", dataset_id: d.datasets[0]?.id || "", models: ["base", ...(done[0] ? [done[0].id] : [])], per_task: 24, max_new_tokens: 12288, batch_tokens: 196608, gpus: 4 };
  let html = `<h1>评测</h1><p class="sub">在保留评测集上生成并以 Cinema Validator 评分：JSON 有效率、校验通过率、每条输出的错误数；C11 另比较与教师选择的一致性。</p>`;
  for (const ev of e.evals) {
    const models = Object.keys(ev.report.models || {});
    const tasks = [...new Set(models.flatMap((m) => Object.keys(ev.report.models[m])))].sort((a, b) => (a === "ALL" ? -1 : b === "ALL" ? 1 : a.localeCompare(b)));
    html += `<h2>${esc(ev.id)} · ${esc(ev.model)}</h2><table><thead><tr><th>任务</th>${models.map((m) => `<th class="num">${esc(m)} 样本</th><th class="num">${esc(m)} JSON 有效</th><th class="num">${esc(m)} 校验通过</th><th class="num">${esc(m)} 错误/条</th>`).join("")}</tr></thead><tbody>
    ${tasks.map((t) => `<tr><td>${esc(t)}</td>${models.map((m) => { const x = ev.report.models[m][t] || {}; return `<td class="num">${fmt(x.n)}</td><td class="num">${pct(x.json_valid)}</td><td class="num">${pct(x.validator_pass)}</td><td class="num">${fmt(x.errors_per_output, 2)}</td>`; }).join("")}</tr>`).join("")}</tbody></table>`;
  }
  html += `<h2>评测任务</h2>${jobsTable(e.jobs)}<h2>新建评测</h2><div class="card"><textarea id="params">${esc(JSON.stringify(def, null, 2))}</textarea><div class="row" style="margin-top:10px"><button id="go">开始评测</button><span id="msg" class="muted"></span></div></div>`;
  view().innerHTML = html;
  $("#go").onclick = async () => { try { const x = await post("/evals", JSON.parse($("#params").value)); location.hash = "#/jobs/" + x.job_id; } catch (er) { $("#msg").innerHTML = `<span class="err">${esc(er.message)}</span>`; } };
};

pages.jobs = async () => {
  const j = await api("/jobs?limit=200");
  view().innerHTML = `<h1>任务</h1><p class="sub">数据集构建在服务进程内运行，可中断后续跑；训练与评测作为独立进程组运行，取消只向该进程组发送信号。</p>${jobsTable(j.jobs)}`;
  every(10000, pages.jobs);
};

pages.job = async (id) => {
  const render = async () => {
    const { job: j } = await api("/jobs/" + id);
    const p = j.progress || {};
    let body = "";
    if (j.kind === "dataset_build" && p.by_generator) {
      body += `<h2>生成器进度</h2><table><thead><tr><th>生成器</th><th class="num">完成</th><th class="num">样本</th><th class="num">修复</th><th class="num">拒绝</th><th class="num">C01 丢弃变体</th><th class="num">错误</th></tr></thead><tbody>${Object.entries(p.by_generator).map(([g, v]) => `<tr><td>${esc(g)}</td><td class="num">${fmt(v.specs_done)}</td><td class="num">${fmt(v.samples)}</td><td class="num">${fmt(v.repaired)}</td><td class="num">${fmt(v.rejected)}</td><td class="num">${fmt(v.variant_dropped)}</td><td class="num">${fmt(v.errors)}</td></tr>`).join("")}</tbody></table>`;
      const t = p.teacher || {};
      body += `<p class="muted">教师调用 ${fmt(t.calls)} 次，失败 ${fmt(t.failures)} 次；输入 ${fmt(t.prompt_tokens)} tokens，输出 ${fmt(t.completion_tokens)} tokens（其中推理 ${fmt(t.reasoning_tokens)}）。</p>`;
      if (j.params?.dataset_id) body += `<p><a href="#/datasets/${esc(j.params.dataset_id)}">查看数据集</a></p>`;
    }
    if (j.kind === "train" || j.kind === "eval") body += `<h2>${j.kind === "train" ? "损失曲线" : "生成进度"}</h2><div id="chart" class="card"></div><h2>日志</h2><pre id="log"></pre>`;
    if (j.kind === "registry_build" && j.status === "succeeded") body += `<h2>统计</h2><pre>${esc(JSON.stringify(p, null, 2))}</pre>`;
    view().innerHTML = `<h1>${esc(KIND[j.kind] || j.kind)} <span class="mono">${esc(j.id)}</span></h1>
    <p class="sub">${esc(j.name)} · ${badge(j.status)} · 创建 ${esc(j.created)} · 开始 ${esc(j.started || "—")} · 结束 ${esc(j.finished || "—")}${j.gpus ? ` · 计算卡 ${esc(j.gpus)}` : ""}${j.pgid ? ` · 进程组 ${j.pgid}` : ""}</p>
    ${j.error ? `<p class="err">${esc(j.error)}</p>` : ""}
    <div class="row">${["running", "waiting", "queued"].includes(j.status) ? `<button class="ghost" id="cancel">取消任务</button>` : ""}${j.kind === "dataset_build" && ["failed", "cancelled", "interrupted"].includes(j.status) ? `<button id="resume">续跑</button>` : ""}</div>
    ${body}<details><summary>参数</summary><pre>${esc(JSON.stringify(j.params, null, 2))}</pre></details>`;
    $("#cancel") && ($("#cancel").onclick = async () => { await post(`/jobs/${id}/cancel`); render(); });
    $("#resume") && ($("#resume").onclick = async () => { await post(`/jobs/${id}/resume`); render(); });
    if (j.kind === "train" || j.kind === "eval") {
      const [m, l] = await Promise.all([api(`/jobs/${id}/metrics`), api(`/jobs/${id}/log?bytes=24000`)]);
      if (j.kind === "train") {
        lineChart($("#chart"), [
          { name: "训练损失", color: "var(--s1)", points: smooth(m.train.map((x) => [x.step, x.loss])) },
          { name: "评测损失", color: "var(--s2)", points: m.eval.map((x) => [x.step, x.loss]) },
        ]);
        const last = m.train[m.train.length - 1];
        if (last) $("#chart").insertAdjacentHTML("beforeend", `<p class="muted">步 ${fmt(last.step)} / ${fmt(last.total_steps)} · 轮次 ${fmt(last.epoch, 2)} · 学习率 ${Number(last.lr).toExponential(2)} · ${fmt(last.tokens_per_sec)} tokens/s · 峰值显存 ${fmt(last.mem_gib, 1)} GiB</p>`);
      } else {
        const pr = m.train.map((x) => [x.step, x.done]);
        lineChart($("#chart"), [{ name: "已生成", color: "var(--s1)", points: pr }], { yLabel: "条数" });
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
  view().innerHTML = `<h1>校验与编译</h1><p class="sub">对任意 Cinema-9B 输出运行 Cinema Validator，或将 H3PromptSchema 渲染为 MiniMax H3 的六段式文本。</p>
  <div class="grid2"><div class="card"><h2 style="margin-top:0">校验</h2><textarea id="vin">${esc(JSON.stringify(sample, null, 2))}</textarea><div class="row" style="margin-top:10px"><button id="vgo">校验</button></div><pre id="vout"></pre></div>
  <div class="card"><h2 style="margin-top:0">H3 渲染</h2><textarea id="hin">{"output": {}}</textarea><div class="row" style="margin-top:10px"><button id="hgo">渲染</button></div><pre id="hout"></pre></div></div>`;
  $("#vgo").onclick = async () => { try { const r = await post("/validate", JSON.parse($("#vin").value)); $("#vout").textContent = JSON.stringify(r.report, null, 2); } catch (e) { $("#vout").textContent = e.message; } };
  $("#hgo").onclick = async () => { try { const r = await post("/compile/h3", JSON.parse($("#hin").value)); $("#hout").textContent = r.text; } catch (e) { $("#hout").textContent = e.message; } };
};

pages.api = async () => {
  const rows = [
    ["GET", "/api/v1/health", "服务健康检查（无需密钥）"],
    ["GET", "/api/v1/overview", "服务、注册库、计算卡、任务与教师用量概览"],
    ["GET", "/api/v1/gpus", "计算卡状态与使用策略"],
    ["GET", "/api/v1/families", "全部模型家族描述"],
    ["GET", "/api/v1/families/{id}", "单个家族描述、提示词方言卡片与其条目"],
    ["GET", "/api/v1/registry", "注册库条目；参数 family、type、availability、status、q、offset、limit"],
    ["GET", "/api/v1/registry/entries/{id}", "单个条目及其候选视图"],
    ["POST", "/api/v1/registry/build", "从本地库扫描与目录快照重建注册库，返回任务编号"],
    ["GET", "/api/v1/datasets", "数据集列表"],
    ["GET", "/api/v1/datasets/defaults", "默认构建参数"],
    ["POST", "/api/v1/datasets", "新建数据集构建；请求体 {name, quotas, effort, eval_percent, eval_min, seed, max_tokens}"],
    ["GET", "/api/v1/datasets/{id}", "数据集统计"],
    ["GET", "/api/v1/datasets/{id}/samples", "样本；参数 task、split、level、offset、limit"],
    ["GET", "/api/v1/datasets/{id}/rejects", "被拒绝的示范及其校验报告"],
    ["GET", "/api/v1/jobs", "任务列表；参数 kind、limit"],
    ["GET", "/api/v1/jobs/{id}", "任务详情与进度"],
    ["POST", "/api/v1/jobs/{id}/cancel", "取消任务"],
    ["POST", "/api/v1/jobs/{id}/resume", "续跑中断或取消的数据集构建"],
    ["GET", "/api/v1/jobs/{id}/log", "日志尾部；参数 bytes"],
    ["GET", "/api/v1/jobs/{id}/metrics", "训练与评测指标序列"],
    ["GET", "/api/v1/runs", "训练任务列表"],
    ["POST", "/api/v1/runs", "新建训练；请求体见训练页默认参数"],
    ["GET", "/api/v1/evals", "评测报告与评测任务"],
    ["POST", "/api/v1/evals", "新建评测；请求体 {name, dataset_id, models, per_task, counts, max_new_tokens, batch_tokens, generation, gpus}"],
    ["POST", "/api/v1/validate", "运行 Cinema Validator；请求体 {task, input, output}"],
    ["POST", "/api/v1/compile/h3", "将 H3PromptSchema 渲染为六段式文本；请求体 {output}"],
    ["POST", "/api/v1/resolve/selection", "将 C11 选择解析为权重、采样与画布数值；请求体 {selection, need}"],
    ["GET", "/api/v1/teacher/usage", "本次服务进程的教师调用用量"],
  ];
  view().innerHTML = `<h1>API 参考</h1><p class="sub">所有接口返回 JSON。除健康检查外均需鉴权：请求头 <code>Authorization: Bearer &lt;访问密钥&gt;</code>，或登录后的会话 Cookie。错误以 <code>{"error": "..."}</code> 返回并带相应状态码。</p>
  <table><thead><tr><th>方法</th><th>路径</th><th>说明</th></tr></thead><tbody>${rows.map(([m, p, d]) => `<tr><td class="mono">${m}</td><td class="mono">${esc(p)}</td><td>${esc(d)}</td></tr>`).join("")}</tbody></table>
  <h2>示例</h2><pre>curl -s -H "Authorization: Bearer $FORGE_KEY" http://&lt;host&gt;:&lt;port&gt;/api/v1/overview

curl -s -X POST -H "Authorization: Bearer $FORGE_KEY" -H "Content-Type: application/json" \\
  -d '{"task":"C11","input":{...},"output":{...}}' http://&lt;host&gt;:&lt;port&gt;/api/v1/validate</pre>`;
};

async function route() {
  clearInterval(timer);
  const h = location.hash.replace(/^#\/?/, "") || "overview";
  const [path, args] = h.split("?");
  const parts = path.split("/");
  document.querySelectorAll(".nav a").forEach((a) => a.classList.toggle("on", a.dataset.r === parts[0]));
  try {
    if (parts[0] === "datasets" && parts[1]) await pages.dataset(parts[1], args);
    else if (parts[0] === "jobs" && parts[1]) await pages.job(parts[1]);
    else if (pages[parts[0]]) await pages[parts[0]](args);
    else await pages.overview();
  } catch (e) {
    view().innerHTML = `<h1>无法加载</h1><p class="err">${esc(e.message)}</p>`;
  }
}
window.addEventListener("hashchange", route);
route();
