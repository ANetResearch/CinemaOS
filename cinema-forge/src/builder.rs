//! Dataset construction (docs/topics/datasets.rst).
//!
//! Every sample follows: seed -> teacher demonstration -> post-processing
//! -> Cinema Validator -> one repair pass -> accept or reject. C01 adds
//! reverse construction of four user levels and a consistency judge.
//! Specs are deterministic from the build seed, so an interrupted build
//! resumes by skipping the specs already recorded as done.

use crate::state::Ctx;
use crate::teacher::Teacher;
use anyhow::{anyhow, Result};
use cinema_ir::compile::{resolve_plan, resolve_selection};
use cinema_ir::family::FamilyDescriptor;
use cinema_ir::registry::{Registry, RegistryEntry};
use cinema_ir::validate::{validate, Report};
use cinema_ir::{user_message, SYSTEM_PROMPT};
use rand::rngs::StdRng;
use rand::seq::SliceRandom;
use rand::{Rng, SeedableRng};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BuildParams {
    pub name: String,
    /// Specs per generator: C01_h3, C01_generic, C02 … C10, C11, C12.
    pub quotas: BTreeMap<String, usize>,
    #[serde(default = "default_effort")]
    pub effort: String,
    #[serde(default = "default_eval")]
    pub eval_percent: u32,
    /// Minimum held-out specs per generator (applied on top of eval_percent).
    #[serde(default = "default_eval_min")]
    pub eval_min: BTreeMap<String, usize>,
    #[serde(default)]
    pub seed: u64,
    #[serde(default = "default_max_tokens")]
    pub max_tokens: u32,
    /// Spec list of the real-prompt generators (C01_real, C01_user), relative to the data
    /// directory; default `private/capture/real_specs.jsonl`.
    #[serde(default)]
    pub real_source: Option<String>,
}

/// Generators whose specs come from a prepared list of real prompts instead of seeds.
pub fn is_real_generator(g: &str) -> bool {
    g == "C01_real" || g == "C01_user"
}

fn default_effort() -> String {
    "high".into()
}
fn default_eval() -> u32 {
    3
}
pub fn default_eval_min() -> BTreeMap<String, usize> {
    let mut m = BTreeMap::new();
    for t in ["C02", "C03", "C04", "C05", "C06", "C07", "C08", "C09", "C10"] {
        m.insert(t.into(), 50);
    }
    m.insert("C01_h3".into(), 40);
    m.insert("C01_generic".into(), 40);
    m.insert("C11".into(), 120);
    m.insert("C12".into(), 120);
    m
}
fn default_max_tokens() -> u32 {
    24000
}

pub fn default_quotas() -> BTreeMap<String, usize> {
    let mut q = BTreeMap::new();
    // V0.2 scale: about 26,000 samples (C01 yields up to five samples per spec).
    q.insert("C01_h3".into(), 1100);
    q.insert("C01_generic".into(), 1000);
    for t in ["C02", "C03", "C04", "C05", "C06", "C07", "C08", "C09", "C10"] {
        q.insert(t.into(), 800);
    }
    q.insert("C11".into(), 6000);
    q.insert("C12".into(), 5000);
    q
}

#[derive(Debug, Clone, Serialize)]
pub struct Spec {
    pub id: String,
    pub generator: String,
    pub task: String,
    pub seed: Value,
    pub extra: Value,
    pub split: String,
}

#[derive(Deserialize)]
struct Seeds {
    genres: Vec<String>,
    formats: Vec<Value>,
    settings: Vec<String>,
    eras: Vec<String>,
    characters: Vec<String>,
    events: Vec<String>,
    emotions: Vec<String>,
    visual_styles: Vec<String>,
    times: Vec<String>,
    weather: Vec<String>,
    products: Vec<String>,
}

fn pick<'a, T>(r: &mut StdRng, v: &'a [T]) -> &'a T {
    &v[r.gen_range(0..v.len())]
}

fn weighted<'a>(r: &mut StdRng, v: &[(&'a str, u32)]) -> &'a str {
    let total: u32 = v.iter().map(|x| x.1).sum();
    let mut x = r.gen_range(0..total);
    for (k, w) in v {
        if x < *w {
            return k;
        }
        x -= w;
    }
    v[0].0
}

/// Deterministic held-out selection within one generator: specs are ordered by the
/// hash of their id and the first max(eval_percent of the quota, eval_min) are held out.
fn assign_splits(specs: &mut [Spec], eval_percent: u32, eval_min: usize) {
    let n = specs.len();
    let k = ((n * eval_percent as usize + 99) / 100).max(eval_min).min(n);
    let mut order: Vec<(Vec<u8>, usize)> = specs.iter().enumerate().map(|(i, s)| (Sha256::digest(s.id.as_bytes()).to_vec(), i)).collect();
    order.sort();
    for s in specs.iter_mut() {
        s.split = "train".into();
    }
    for (_, i) in order.into_iter().take(k) {
        specs[i].split = "eval".into();
    }
}

fn make_seed(r: &mut StdRng, s: &Seeds) -> Value {
    let n_chars = r.gen_range(1..=3);
    let mut chars: Vec<&String> = s.characters.choose_multiple(r, n_chars).collect();
    chars.shuffle(r);
    let fmt = pick(r, &s.formats).clone();
    let mut v = json!({
        "genre": pick(r, &s.genres),
        "format": fmt,
        "setting": pick(r, &s.settings),
        "era": pick(r, &s.eras),
        "characters": chars,
        "event": pick(r, &s.events),
        "emotion": pick(r, &s.emotions),
        "visual_style": pick(r, &s.visual_styles),
        "time": pick(r, &s.times),
        "weather": pick(r, &s.weather),
    });
    if v["format"]["id"] == "commercial" || v["format"]["id"] == "social_ad" || v["format"]["id"] == "product_showcase" {
        v["product"] = json!(pick(r, &s.products));
    }
    v
}

const H3_ASPECTS: [&str; 7] = ["16:9", "9:16", "1:1", "4:3", "3:4", "3:2", "2:3"];
const H3_DURATIONS: [u32; 9] = [4, 5, 6, 8, 10, 12, 15, 5, 8];

/// Deterministic spec list for a build.
pub fn plan_specs(p: &BuildParams, seeds_yaml: &str, reg: &Registry) -> Result<Vec<Spec>> {
    let seeds: Seeds = serde_yaml::from_str(seeds_yaml)?;
    let mut out = vec![];
    for (gen, &n) in &p.quotas {
        if is_real_generator(gen) {
            continue;
        }
        let mut r = StdRng::seed_from_u64(p.seed ^ u64::from_be_bytes(Sha256::digest(gen.as_bytes())[..8].try_into().unwrap()));
        let generic_targets = generic_targets(reg);
        for i in 0..n {
            let id = format!("{gen}-{i:05}");
            let seed = make_seed(&mut r, &seeds);
            let fmt_aspect = seed["format"]["aspect"].as_str().unwrap_or("16:9").to_string();
            let (task, extra) = match gen.as_str() {
                "C01_h3" => {
                    let mode = weighted(&mut r, &[("ref2va", 55), ("fl2va", 30), ("hybrid", 15)]);
                    let pictures: u32 = match mode {
                        "fl2va" => *[1u32, 1, 2].choose(&mut r).unwrap(),
                        "hybrid" => r.gen_range(2..=4),
                        _ => *[1u32, 2, 2, 3, 3, 4, 5].choose(&mut r).unwrap(),
                    };
                    let audio_refs = if mode == "ref2va" && r.gen_bool(0.25) { 1 } else { 0 };
                    let dialogue = weighted(&mut r, &[("none", 25), ("few", 50), ("several", 25)]);
                    let aspect = if r.gen_bool(0.6) { fmt_aspect.clone() } else { pick(&mut r, &H3_ASPECTS).to_string() };
                    let duration = *pick(&mut r, &H3_DURATIONS);
                    let pic1 = match mode {
                        "fl2va" | "hybrid" => "first_frame",
                        _ => weighted(&mut r, &[("keyframe", 45), ("character", 45), ("location", 10)]),
                    };
                    ("C01", json!({"family": "minimax-h3", "mode": mode, "pictures": pictures, "audio_refs": audio_refs, "dialogue": dialogue, "aspect": aspect, "duration": duration, "pic1_kind": pic1}))
                }
                "C01_generic" => {
                    let (fam, mode) = pick(&mut r, &generic_targets).clone();
                    let f = reg.family(&fam);
                    let aspects = f.map(|f| f.canvas.aspect_ratios.clone()).unwrap_or_default();
                    let aspect = if aspects.iter().any(|a| *a == fmt_aspect) && r.gen_bool(0.6) {
                        fmt_aspect.clone()
                    } else if aspects.is_empty() {
                        String::new()
                    } else {
                        pick(&mut r, &aspects).clone()
                    };
                    let dur = f.and_then(|f| f.canvas.duration_sec.clone()).map(|d| {
                        let lo = d.min.ceil() as u32;
                        let hi = (d.max.floor() as u32).min(if f.map(|f| f.modality == "audio").unwrap_or(false) { 180 } else { 10 });
                        r.gen_range(lo..=hi.max(lo))
                    });
                    let refs = match mode.as_str() {
                        "edit" => r.gen_range(1..=3),
                        "i2v" | "i2i" => 1,
                        _ => 0,
                    };
                    let vocals = f.map(|f| f.modality == "audio").unwrap_or(false) && r.gen_bool(0.6);
                    ("C01", json!({"family": fam, "mode": mode, "aspect": aspect, "duration": dur, "refs": refs, "vocals": vocals}))
                }
                "C08" => ("C08", json!({"edit_mode": if r.gen_bool(0.5) { "pre_edit" } else { "post_edit" }})),
                "C10" => ("C10", json!({"artifact": weighted(&mut r, &[("script", 25), ("storyboard", 30), ("h3_prompt", 25), ("production_plan", 20)])})),
                "C11" => {
                    let stage = weighted(&mut r, &[("shot_video", 45), ("keyframe", 25), ("asset_image", 20), ("music", 5), ("upscale", 5)]);
                    let mode = match stage {
                        "shot_video" => weighted(&mut r, &[("ref2va", 30), ("fl2va", 22), ("hybrid", 6), ("i2v", 24), ("t2v", 18)]),
                        "keyframe" => weighted(&mut r, &[("t2i", 70), ("edit", 30)]),
                        "asset_image" => weighted(&mut r, &[("t2i", 50), ("edit", 50)]),
                        "music" => "text2music",
                        _ => "video_upscale",
                    };
                    let license = if r.gen_bool(0.6) { "commercial" } else { "any" };
                    let quality = weighted(&mut r, &[("draft", 25), ("balanced", 40), ("final", 35)]);
                    ("C11", json!({"stage": stage, "mode": mode, "license": license, "quality": quality, "rng": r.gen::<u64>()}))
                }
                "C12" => {
                    let dur = *[15u32, 20, 30, 30, 45, 60, 90].choose(&mut r).unwrap();
                    let license = if r.gen_bool(0.6) { "commercial" } else { "any" };
                    let quality = weighted(&mut r, &[("draft", 20), ("balanced", 45), ("final", 35)]);
                    ("C12", json!({"aspect": fmt_aspect, "duration": dur, "license": license, "quality": quality, "rng": r.gen::<u64>()}))
                }
                t => (t, json!({})),
            };
            let task = task.to_string();
            out.push(Spec { split: String::new(), id, generator: gen.clone(), task, seed, extra });
        }
        let start = out.len() - n;
        assign_splits(&mut out[start..], p.eval_percent, p.eval_min.get(gen.as_str()).copied().unwrap_or(0));
    }
    Ok(out)
}

/// Specs of the real-prompt generators, read in file order from the prepared list (held-out
/// entries first, so a quota keeps every eval entry). Each line is
/// `{"id", "generator", "split", "extra"}`; `extra` carries the prompt and its references.
pub fn plan_real_specs(p: &BuildParams, data_dir: &Path) -> Result<Vec<Spec>> {
    if !p.quotas.keys().any(|g| is_real_generator(g)) {
        return Ok(vec![]);
    }
    let rel = p.real_source.clone().unwrap_or_else(|| "private/capture/real_specs.jsonl".into());
    if rel.starts_with('/') || rel.split('/').any(|c| c == "..") {
        return Err(anyhow!("real_source must be a relative path inside the data directory"));
    }
    let text = std::fs::read_to_string(data_dir.join(&rel)).map_err(|e| anyhow!("real_source {rel}: {e}"))?;
    let mut taken: HashMap<String, usize> = HashMap::new();
    let mut out = vec![];
    for line in text.lines().filter(|l| !l.trim().is_empty()) {
        let v: Value = serde_json::from_str(line)?;
        let (Some(g), Some(id)) = (v["generator"].as_str(), v["id"].as_str()) else { continue };
        let Some(&n) = p.quotas.get(g) else { continue };
        let c = taken.entry(g.to_string()).or_default();
        if *c >= n {
            continue;
        }
        *c += 1;
        out.push(Spec {
            split: if v["split"] == "eval" { "eval".into() } else { "train".into() },
            id: id.to_string(),
            generator: g.to_string(),
            task: "C01".into(),
            seed: json!({}),
            extra: v["extra"].clone(),
        });
    }
    Ok(out)
}

/// (family, mode) pairs covered by C01_generic: every prompt-taking family except H3 video.
fn generic_targets(reg: &Registry) -> Vec<(String, String)> {
    let mut v = vec![];
    for f in &reg.families {
        if f.is_structured_h3() || f.prompt_dialect.style == "none" || f.prompt_dialect.style.is_empty() {
            continue;
        }
        for m in &f.modes {
            if matches!(m.id.as_str(), "repaint" | "cover" | "video_upscale" | "image_upscale") {
                continue;
            }
            // Tier-A image families appear twice to weight them.
            v.push((f.family.clone(), m.id.clone()));
            if f.tier == "A" {
                v.push((f.family.clone(), m.id.clone()));
            }
        }
    }
    v
}

// ---------------------------------------------------------------- runtime

pub struct Templates {
    dir: PathBuf,
    system: String,
    h3_format: String,
    h3_exemplar: String,
}

impl Templates {
    pub fn load(repo: &Path, data: &Path) -> Result<Self> {
        let dir = repo.join("cinema-datasets/tasks");
        let system = std::fs::read_to_string(dir.join("teacher_system.md"))?;
        let private = data.join("private/exemplars");
        let h3_format = std::fs::read_to_string(private.join("h3_format.md")).unwrap_or_default();
        let h3_exemplar = std::fs::read_to_string(private.join("h3_exemplar.txt")).unwrap_or_else(|_| "（未提供示例）".into());
        Ok(Templates { dir, system, h3_format, h3_exemplar })
    }
    fn get(&self, name: &str) -> Result<String> {
        Ok(std::fs::read_to_string(self.dir.join(name))?)
    }
    fn system_for(&self, h3: bool) -> String {
        if h3 && !self.h3_format.is_empty() {
            format!("{}\n\n# MiniMax H3 提示词格式参考（文本渲染格式；本任务以 JSON 字段输出同样内容）\n{}", self.system, self.h3_format)
        } else {
            self.system.clone()
        }
    }
}

fn fill(t: &str, kv: &[(&str, String)]) -> String {
    let mut s = t.to_string();
    for (k, v) in kv {
        s = s.replace(&format!("{{{{{k}}}}}"), v);
    }
    s
}

fn pretty(v: &Value) -> String {
    serde_json::to_string_pretty(v).unwrap_or_default()
}

pub struct Shared {
    pub out: Mutex<std::fs::File>,
    pub rejects: Mutex<std::fs::File>,
    pub done: Mutex<std::fs::File>,
    pub stats: Mutex<BTreeMap<String, BTreeMap<String, u64>>>,
}

impl Shared {
    fn bump(&self, gen: &str, key: &str, n: u64) {
        let mut s = self.stats.lock().unwrap();
        *s.entry(gen.to_string()).or_default().entry(key.to_string()).or_default() += n;
    }
    fn write_sample(&self, v: &Value) {
        let mut f = self.out.lock().unwrap();
        let _ = writeln!(f, "{}", v);
    }
    fn write_reject(&self, v: &Value) {
        let mut f = self.rejects.lock().unwrap();
        let _ = writeln!(f, "{}", v);
    }
    fn mark_done(&self, id: &str) {
        let mut f = self.done.lock().unwrap();
        let _ = writeln!(f, "{id}");
        let _ = f.flush();
    }
}

fn sample(spec: &Spec, level: &str, input: &Value, output: &Value, meta: Value) -> Value {
    json!({
        "id": format!("{}:{level}", spec.id),
        "task": spec.task,
        "generator": spec.generator,
        "seed_id": spec.id,
        "split": spec.split,
        "level": level,
        "messages": [
            {"role": "system", "content": SYSTEM_PROMPT},
            {"role": "user", "content": user_message(&spec.task, input)},
            {"role": "assistant", "content": serde_json::to_string(output).unwrap_or_default()},
        ],
        "input": input,
        "output": output,
        "meta": meta,
    })
}

struct Gen<'a> {
    /// None for offline demonstrations (answers written outside the console).
    t: Option<&'a Teacher>,
    tpl: &'a Templates,
    reg: &'a Registry,
    effort: &'a str,
    max_tokens: u32,
    data: &'a Path,
}

/// The extracted dialogue lines of a real prompt, numbered for the teacher.
fn numbered(lines: &[String]) -> String {
    if lines.is_empty() {
        return "（无台词，dialogue 为空数组）".into();
    }
    lines.iter().enumerate().map(|(i, l)| format!("{}. {l}", i + 1)).collect::<Vec<_>>().join("\n")
}

fn squash(s: &str) -> String {
    s.chars().filter(|c| !c.is_whitespace()).collect()
}

impl<'a> Gen<'a> {
    fn teacher(&self) -> Result<&'a Teacher> {
        self.t.ok_or_else(|| anyhow!("teacher is not configured"))
    }

    fn author(&self) -> String {
        self.t.map(|t| t.model().to_string()).unwrap_or_else(|| "offline".into())
    }

    async fn ask(&self, h3: bool, prompt: &str) -> Result<Value> {
        self.teacher()?.chat_json(&self.tpl.system_for(h3), prompt, self.effort, self.max_tokens).await
    }

    /// Auxiliary calls (reverse construction, consistency judge) at a lighter effort.
    async fn ask_aux(&self, prompt: &str) -> Result<Value> {
        let eff = if self.effort == "high" || self.effort == "xhigh" { "medium" } else { self.effort };
        self.teacher()?.chat_json(&self.tpl.system, prompt, eff, self.max_tokens).await
    }

    /// Validate `check(v)`; on failure ask the teacher once to repair `v`.
    async fn validated<F>(&self, h3: bool, v: Value, check: F) -> Result<(Value, Report, bool)>
    where
        F: Fn(&Value) -> Report,
    {
        let rep = check(&v);
        if rep.ok {
            return Ok((v, rep, false));
        }
        let prompt = format!(
            "下面的 JSON 未通过 Cinema Validator 校验。逐条修正下列问题，保持其余内容不变，只输出修正后的完整 JSON（结构与原来相同）。\n\n## 问题\n{}\n\n## 原 JSON\n{}",
            rep.errors.iter().map(|e| format!("- {e}")).collect::<Vec<_>>().join("\n"),
            serde_json::to_string(&v)?
        );
        let fixed = self.ask(h3, &prompt).await?;
        let rep2 = check(&fixed);
        Ok((fixed, rep2, true))
    }

    async fn c01(&self, spec: &Spec, sh: &Shared) -> Result<()> {
        let x = &spec.extra;
        let fam_id = x["family"].as_str().unwrap_or("");
        let mode = x["mode"].as_str().unwrap_or("").to_string();
        let fam = self.reg.family(fam_id).ok_or_else(|| anyhow!("family {fam_id} missing"))?;
        let h3 = fam.is_structured_h3();
        let prompt = if h3 {
            let pictures = x["pictures"].as_u64().unwrap_or(1);
            let mode_rules = match mode.as_str() {
                "fl2va" => format!("本模式为首尾帧生成：<Picture 1> 是首帧画面（kind 为 first_frame），description 写清首帧的完整构图、地点、光线与站位；{}subject_definitions 中 <Subject 1> 的 role 写 the opening frame of this shot (composition, lighting and blocking reference)，并以 Blocking lock 结尾；镜头从首帧开始，动作自然展开。",
                    if pictures >= 2 { "<Picture 2> 是尾帧画面（kind 为 last_frame），镜头最终落在尾帧构图上；" } else { "" }),
                "hybrid" => "本模式为首帧加参考：<Picture 1> 是首帧画面（kind 为 first_frame），其余图片是人物、场景或道具参考；<Subject 1> 写首帧构图并以 Blocking lock 结尾，其余主体写身份细节与 Costume lock。".to_string(),
                _ => match x["pic1_kind"].as_str() {
                    Some("keyframe") => "<Picture 1> 是本镜头的分镜关键帧（kind 为 keyframe），<Subject 1> 写开场画面的构图、地点、光线与站位（serving as composition, lighting and blocking reference）并以 Blocking lock 结尾；其余图片为人物、场景或道具参考。".to_string(),
                    Some("location") => "<Picture 1> 是场景参考（kind 为 location），其余图片为人物或道具参考。".to_string(),
                    _ => "图片为人物、场景或道具参考（kind 为 character、location 或 prop），至少一张为人物。".to_string(),
                },
            };
            let dh = match x["dialogue"].as_str() {
                Some("none") => "没有台词（dialogue 为空数组）".to_string(),
                Some("several") => "3–4 句中文台词，总字数与时长相称".to_string(),
                _ => "1–2 句中文台词，总字数与时长相称".to_string(),
            };
            fill(&self.tpl.get("C01_h3.md")?, &[
                ("SEED", pretty(&spec.seed)),
                ("FAMILY_CARD", pretty(&fam.card())),
                ("MODE", mode.clone()),
                ("PIC1_KIND", x["pic1_kind"].as_str().unwrap_or("character").into()),
                ("PICTURES", pictures.to_string()),
                ("AUDIO_REFS", x["audio_refs"].to_string()),
                ("DIALOGUE_HINT", dh),
                ("ASPECT", x["aspect"].as_str().unwrap_or("16:9").into()),
                ("DURATION", x["duration"].to_string()),
                ("MODE_RULES", mode_rules),
                ("EXEMPLAR_H3", self.tpl.h3_exemplar.clone()),
            ])
        } else {
            let refs = x["refs"].as_u64().unwrap_or(0);
            let mut constraints = json!({"aspect_ratio": x["aspect"], "resolution": fam.canvas.resolutions.first()});
            if !x["duration"].is_null() {
                constraints["duration_sec"] = x["duration"].clone();
            }
            if fam.modality == "audio" {
                constraints = json!({"duration_sec": x["duration"], "vocals": x["vocals"]});
            }
            let (kind, rules) = match mode.as_str() {
                "edit" => ("subject | style | scene", format!("references 给出 {refs} 张参考图，slot 依次为 image 1、image 2 ……；prompt 中按这些编号指代参考图，写清改什么、保留什么。")),
                "i2v" => ("first_frame", "references 给出 1 张首帧（slot 为 image 1），prompt 写首帧之后的运动与镜头，不重复描述首帧中已有的静态细节。".to_string()),
                "i2i" => ("init_image", "references 给出 1 张初始图（slot 为 image 1），prompt 写目标画面。".to_string()),
                _ => ("none", "references 为空数组。".to_string()),
            };
            fill(&self.tpl.get("C01_generic.md")?, &[
                ("SEED", pretty(&spec.seed)),
                ("FAMILY_NAME", fam.display_name.clone()),
                ("FAMILY_CARD", pretty(&fam.card())),
                ("MODE", mode.clone()),
                ("TARGET", format!("{}/{}", fam.family, mode)),
                ("REF_KIND", kind.into()),
                ("REF_RULES", rules),
                ("CONSTRAINTS", constraints.to_string()),
            ])
        };
        let raw = self.ask(h3, &prompt).await?;
        let reg = self.reg;
        let card = fam.card();
        let target = json!({"family": fam.family, "mode": mode});
        let mk_input = |req: &Value, text_key: &str, text: &Value, level: &str| -> Value {
            json!({
                "user_level": level,
                text_key: text,
                "target": target,
                "family_card": card,
                "references": req.get("references").cloned().unwrap_or(json!([])),
                "dialogue": req.get("dialogue").cloned().unwrap_or(json!([])),
                "constraints": req.get("constraints").cloned().unwrap_or(json!({})),
            })
        };
        let check = |v: &Value| -> Report {
            let req = v.get("request").cloned().unwrap_or(json!({}));
            let out = v.get("output").cloned().unwrap_or(json!({}));
            let input = mk_input(&req, "request_text", &req.get("brief").cloned().unwrap_or(json!("")), "brief");
            validate("C01", &input, &out, reg)
        };
        let (v, rep, repaired) = self.validated(h3, raw, check).await?;
        if !rep.ok {
            sh.bump(&spec.generator, "rejected", 1);
            sh.write_reject(&json!({"spec": spec, "stage": "validate", "report": rep, "value": v}));
            return Ok(());
        }
        if repaired {
            sh.bump(&spec.generator, "repaired", 1);
        }
        let req = v["request"].clone();
        let out = v["output"].clone();
        let rendered = if h3 { cinema_ir::h3::render(&out).ok() } else { None };
        let base_meta = json!({"family": fam.family, "mode": mode, "repaired": repaired, "warnings": rep.warnings, "teacher": self.author(), "rendered": rendered});
        let brief_input = mk_input(&req, "request_text", &req["brief"], "brief");
        sh.write_sample(&sample(spec, "brief", &brief_input, &out, base_meta.clone()));
        sh.bump(&spec.generator, "samples", 1);

        // Reverse construction of four user levels, then the consistency judge.
        let rev = fill(&self.tpl.get("C01_reverse.md")?, &[
            ("REQUEST", pretty(&req)),
            ("OUTPUT", serde_json::to_string(&out)?),
            ("LANG_HINT", if fam.modality == "audio" { "；技术创作者可以使用英文风格标签".into() } else { "；技术创作者可以使用英文模型名与参数名".to_string() }),
        ]);
        let variants = match self.ask_aux(&rev).await {
            Ok(v) => v.get("variants").and_then(Value::as_array).cloned().unwrap_or_default(),
            Err(e) => {
                sh.bump(&spec.generator, "reverse_failed", 1);
                tracing::warn!("reverse {}: {e}", spec.id);
                vec![]
            }
        };
        if variants.is_empty() {
            return Ok(());
        }
        let attach: Vec<Value> = variants
            .iter()
            .map(|vv| json!({"level": vv["level"], "user_text": vv["user_text"], "attachments": {"target": target, "references": req.get("references"), "dialogue": req.get("dialogue"), "constraints": req.get("constraints")}}))
            .collect();
        let judge = fill(&self.tpl.get("C01_judge.md")?, &[("OUTPUT", serde_json::to_string(&out)?), ("VARIANTS", pretty(&json!(attach)))]);
        let judged: HashMap<String, Value> = match self.ask_aux(&judge).await {
            Ok(j) => j
                .get("results")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(|r| Some((r.get("level")?.as_str()?.to_string(), r.clone())))
                .collect(),
            Err(_) => HashMap::new(),
        };
        for vv in &variants {
            let (Some(level), Some(text)) = (vv["level"].as_str(), vv.get("user_text")) else { continue };
            if !matches!(level, "novice" | "creator" | "director" | "technical") || text.as_str().map(str::is_empty).unwrap_or(true) {
                continue;
            }
            let verdict = judged.get(level).cloned().unwrap_or(Value::Null);
            if verdict.get("keep").and_then(Value::as_bool) != Some(true) {
                sh.bump(&spec.generator, "variant_dropped", 1);
                sh.write_reject(&json!({"spec": spec, "stage": "judge", "level": level, "user_text": text, "verdict": verdict}));
                continue;
            }
            let input = mk_input(&req, "request_text", text, level);
            let mut meta = base_meta.clone();
            meta["judge"] = verdict;
            sh.write_sample(&sample(spec, level, &input, &out, meta));
            sh.bump(&spec.generator, "samples", 1);
        }
        Ok(())
    }

    async fn simple(&self, spec: &Spec, sh: &Shared) -> Result<()> {
        let file = format!("{}.md", spec.task);
        let prompt = fill(&self.tpl.get(&file)?, &[
            ("SEED", pretty(&spec.seed)),
            ("EDIT_MODE", spec.extra["edit_mode"].as_str().unwrap_or("pre_edit").into()),
            ("ARTIFACT", spec.extra["artifact"].as_str().unwrap_or("storyboard").into()),
        ]);
        let raw = self.ask(false, &prompt).await?;
        let reg = self.reg;
        let task = spec.task.clone();
        let check = |v: &Value| validate(&task, v.get("input").unwrap_or(&Value::Null), v.get("output").unwrap_or(&Value::Null), reg);
        let (v, rep, repaired) = self.validated(false, raw, check).await?;
        if !rep.ok {
            sh.bump(&spec.generator, "rejected", 1);
            sh.write_reject(&json!({"spec": spec, "stage": "validate", "report": rep, "value": v}));
            return Ok(());
        }
        if repaired {
            sh.bump(&spec.generator, "repaired", 1);
        }
        let meta = json!({"repaired": repaired, "warnings": rep.warnings, "teacher": self.author(), "extra": spec.extra});
        sh.write_sample(&sample(spec, "default", &v["input"], &v["output"], meta));
        sh.bump(&spec.generator, "samples", 1);
        Ok(())
    }

    async fn c11(&self, spec: &Spec, sh: &Shared) -> Result<()> {
        let x = &spec.extra;
        let mode = x["mode"].as_str().unwrap_or("t2i");
        let license = x["license"].as_str().unwrap_or("any");
        let mut r = StdRng::seed_from_u64(x["rng"].as_u64().unwrap_or(1));
        let Some(cands) = c11_candidates(self.reg, mode, license, &mut r) else {
            sh.bump(&spec.generator, "skipped_no_candidates", 1);
            return Ok(());
        };
        let fams: Vec<&FamilyDescriptor> = {
            let mut seen = HashSet::new();
            cands.iter().filter(|c| c.kind == "model").filter_map(|c| self.reg.family(&c.base_family)).filter(|f| seen.insert(f.family.clone())).collect()
        };
        let cand_views: Vec<Value> = cands.iter().map(|c| c.candidate_view()).collect();
        let fam_cards: Vec<Value> = fams.iter().map(|f| compact_family(f)).collect();
        let prompt = fill(&self.tpl.get("C11.md")?, &[
            ("SEED", pretty(&spec.seed)),
            ("STAGE", x["stage"].as_str().unwrap_or("").into()),
            ("MODE", mode.into()),
            ("LICENSE", license.into()),
            ("QUALITY", x["quality"].as_str().unwrap_or("balanced").into()),
            ("CANDIDATES", serde_json::to_string(&cand_views)?),
            ("FAMILY_CARDS", serde_json::to_string(&fam_cards)?),
        ]);
        let raw = self.ask(false, &prompt).await?;
        let reg = self.reg;
        let constraints = json!({"license": license, "quality_priority": x["quality"]});
        let mk_input = |v: &Value| json!({"need": v.get("need").cloned().unwrap_or(json!({})), "constraints": constraints, "candidates": cand_views, "families": fam_cards});
        let check = |v: &Value| validate("C11", &mk_input(v), v.get("selection").unwrap_or(&Value::Null), reg);
        let (v, rep, repaired) = self.validated(false, raw, check).await?;
        if !rep.ok {
            sh.bump(&spec.generator, "rejected", 1);
            sh.write_reject(&json!({"spec": spec, "stage": "validate", "report": rep, "value": v}));
            return Ok(());
        }
        if repaired {
            sh.bump(&spec.generator, "repaired", 1);
        }
        let resolved = resolve_selection(&v["selection"], &v["need"], self.reg);
        let meta = json!({"repaired": repaired, "warnings": rep.warnings, "teacher": self.author(), "extra": spec.extra, "resolved": resolved});
        sh.write_sample(&sample(spec, "default", &mk_input(&v), &v["selection"], meta));
        sh.bump(&spec.generator, "samples", 1);
        Ok(())
    }

    async fn c12(&self, spec: &Spec, sh: &Shared) -> Result<()> {
        let x = &spec.extra;
        let license = x["license"].as_str().unwrap_or("any");
        let mut r = StdRng::seed_from_u64(x["rng"].as_u64().unwrap_or(1));
        let registry = c12_registry(self.reg, license, &mut r);
        let fam_ids: HashSet<&str> = registry["models"].as_array().into_iter().flatten().filter_map(|m| m["base_family"].as_str()).collect();
        let fam_cards: Vec<Value> = self.reg.families.iter().filter(|f| fam_ids.contains(f.family.as_str())).map(compact_family).collect();
        let prompt = fill(&self.tpl.get("C12.md")?, &[
            ("SEED", pretty(&spec.seed)),
            ("REGISTRY", serde_json::to_string(&registry)?),
            ("FAMILY_CARDS", serde_json::to_string(&fam_cards)?),
            ("ASPECT", x["aspect"].as_str().unwrap_or("16:9").into()),
            ("DURATION", x["duration"].to_string()),
            ("QUALITY", x["quality"].as_str().unwrap_or("balanced").into()),
            ("LICENSE", license.into()),
        ]);
        let raw = self.ask(false, &prompt).await?;
        let reg = self.reg;
        let mk_input = |v: &Value| {
            let mut i = v.get("request").cloned().unwrap_or(json!({}));
            if !i.is_object() {
                i = json!({});
            }
            i["registry"] = registry.clone();
            i["families"] = json!(fam_cards);
            i
        };
        let check = |v: &Value| validate("C12", &mk_input(v), v.get("plan").unwrap_or(&Value::Null), reg);
        let (v, rep, repaired) = self.validated(false, raw, check).await?;
        if !rep.ok {
            sh.bump(&spec.generator, "rejected", 1);
            sh.write_reject(&json!({"spec": spec, "stage": "validate", "report": rep, "value": v}));
            return Ok(());
        }
        if repaired {
            sh.bump(&spec.generator, "repaired", 1);
        }
        let resolved = resolve_plan(&v["plan"], self.reg);
        let meta = json!({"repaired": repaired, "warnings": rep.warnings, "teacher": self.author(), "extra": spec.extra, "resolved": resolved});
        sh.write_sample(&sample(spec, "default", &mk_input(&v), &v["plan"], meta));
        sh.bump(&spec.generator, "samples", 1);
        Ok(())
    }
}

impl<'a> Gen<'a> {
    /// Image parts for the teacher (`<Picture N>` label then the image) and the number attached.
    fn image_parts(&self, x: &Value) -> (Vec<Value>, usize, usize) {
        use base64::Engine as _;
        let imgs = x["images"].as_array().cloned().unwrap_or_default();
        let mut parts = vec![];
        let mut sent = 0;
        for (i, im) in imgs.iter().enumerate() {
            let Some(f) = im["file"].as_str() else { continue };
            if f.starts_with('/') || f.split('/').any(|c| c == "..") {
                continue;
            }
            let Ok(b) = std::fs::read(self.data.join("private/capture").join(f)) else { continue };
            let mime = im["mime"].as_str().unwrap_or("image/webp");
            parts.push(json!({"type": "text", "text": format!("<Picture {}>", i + 1)}));
            parts.push(json!({"type": "image_url", "image_url": {"url": format!("data:{mime};base64,{}", base64::engine::general_purpose::STANDARD.encode(b))}}));
            sent += 1;
        }
        (parts, sent, imgs.len())
    }

    fn real_common(&self, x: &Value, tpl: &str, extra: &[(&str, String)]) -> Result<(Value, String, String, f64, usize, usize)> {
        let fam = self.reg.family("minimax-h3").ok_or_else(|| anyhow!("family minimax-h3 missing"))?;
        let mode = x["mode"].as_str().unwrap_or("ref2va").to_string();
        let aspect = x["aspect"].as_str().unwrap_or("16:9").to_string();
        let dur = x["duration"].as_f64().unwrap_or(10.0);
        let (imgs, sent, n_pic) = self.image_parts(x);
        let n_aud = x["audio"].as_array().map(Vec::len).unwrap_or(0);
        let note = if sent == n_pic { String::new() } else { format!("；其中 {} 张没有随附，只能依据文字推断", n_pic - sent) };
        let mut kv: Vec<(&str, String)> = vec![
            ("MODE", mode.clone()),
            ("ASPECT", aspect.clone()),
            ("DURATION", format!("{dur}")),
            ("PICTURES", n_pic.to_string()),
            ("IMAGES_NOTE", note),
            ("AUDIO_REFS", n_aud.to_string()),
            ("FAMILY_CARD", pretty(&fam.card())),
        ];
        kv.extend(extra.iter().cloned());
        let text = fill(&self.tpl.get(tpl)?, &kv);
        let mut parts = vec![json!({"type": "text", "text": text})];
        parts.extend(imgs);
        Ok((json!(parts), mode, aspect, dur, n_pic, n_aud))
    }

    /// Fix the request attachments to the known facts: constraints, and one reference per slot.
    fn pin_request(req: &mut Value, aspect: &str, dur: f64, n_pic: usize, n_aud: usize) -> Result<(), String> {
        if !req.is_object() {
            return Err("request is not an object".into());
        }
        if !req["constraints"].is_object() {
            req["constraints"] = json!({});
        }
        req["constraints"]["aspect_ratio"] = json!(aspect);
        req["constraints"]["duration_sec"] = json!(dur);
        if !req["constraints"]["score_in_clip"].is_boolean() {
            req["constraints"]["score_in_clip"] = json!(false);
        }
        let refs = req["references"].as_array().cloned().unwrap_or_default();
        let mut want: Vec<String> = (1..=n_pic).map(|i| format!("<Picture {i}>")).collect();
        want.extend((1..=n_aud).map(|i| format!("<Audio {i}>")));
        let mut fixed = vec![];
        for w in &want {
            match refs.iter().find(|r| r["slot"].as_str() == Some(w.as_str())) {
                Some(r) => fixed.push(r.clone()),
                None => return Err(format!("reference {w} missing")),
            }
        }
        req["references"] = json!(fixed);
        Ok(())
    }

    fn real_input(req: &Value, card: &Value, mode: &str, level: &str, text: &Value) -> Value {
        json!({
            "user_level": level,
            "request_text": text,
            "target": {"family": "minimax-h3", "mode": mode, "output_format": "text"},
            "family_card": card,
            "references": req.get("references").cloned().unwrap_or(json!([])),
            "dialogue": req.get("dialogue").cloned().unwrap_or(json!([])),
            "constraints": req.get("constraints").cloned().unwrap_or(json!({})),
        })
    }

    /// C01_real: a real professional H3 prompt is the demonstration; the teacher assesses it,
    /// restores the request and writes three user levels, then the consistency judge runs.
    async fn real(&self, spec: &Spec, sh: &Shared) -> Result<()> {
        let content = self.task_content(spec)?;
        let t = self.teacher()?;
        let v = t.chat_content_json(&self.tpl.system, content, self.effort, self.max_tokens).await?;
        self.real_finish(spec, sh, v, &t.model(), None).await
    }

    /// The task a real-prompt spec poses: the filled template, with the reference images
    /// attached when they are available.
    fn task_content(&self, spec: &Spec) -> Result<Value> {
        let x = &spec.extra;
        let prompt = x["prompt"].as_str().unwrap_or("").trim().to_string();
        Ok(match spec.generator.as_str() {
            "C01_real" => {
                let lines = cinema_ir::validate::h3_text_lines(&prompt);
                self.real_common(x, "C01_real.md", &[("PROMPT", prompt), ("LINES", numbered(&lines))])?.0
            }
            "C01_user" => {
                let ex = x["exemplars"].as_array().cloned().unwrap_or_default();
                let exs = |i: usize| ex.get(i).and_then(Value::as_str).unwrap_or("（未提供）").to_string();
                self.real_common(x, "C01_user.md", &[("USER_TEXT", prompt), ("EXEMPLAR_1", exs(0)), ("EXEMPLAR_2", exs(1))])?.0
            }
            g => return Err(anyhow!("generator {g} has no task text")),
        })
    }

    /// Mode, aspect ratio, duration and reference counts of a real-prompt spec.
    fn real_facts(x: &Value) -> (String, String, f64, usize, usize) {
        (
            x["mode"].as_str().unwrap_or("ref2va").to_string(),
            x["aspect"].as_str().unwrap_or("16:9").to_string(),
            x["duration"].as_f64().unwrap_or(10.0),
            x["images"].as_array().map(Vec::len).unwrap_or(0),
            x["audio"].as_array().map(Vec::len).unwrap_or(0),
        )
    }

    /// Checks and sample writing for a C01_real answer. `offline` carries the consistency
    /// verdicts written with an offline answer (absent: every level kept); with None the
    /// teacher judges.
    async fn real_finish(&self, spec: &Spec, sh: &Shared, v: Value, author: &str, offline: Option<HashMap<String, Value>>) -> Result<()> {
        let x = &spec.extra;
        let prompt = x["prompt"].as_str().unwrap_or("").trim().to_string();
        let lines = cinema_ir::validate::h3_text_lines(&prompt);
        let (mode, aspect, dur, n_pic, n_aud) = Self::real_facts(x);
        let a = v["assessment"].clone();
        let score = a["score"].as_f64().unwrap_or(0.0);
        if a["keep"].as_bool() != Some(true) || score < 4.0 {
            sh.bump(&spec.generator, "assess_dropped", 1);
            sh.write_reject(&json!({"id": spec.id, "generator": spec.generator, "stage": "assess", "assessment": a}));
            return Ok(());
        }
        let mut req = v["request"].clone();
        if let Err(e) = Self::pin_request(&mut req, &aspect, dur, n_pic, n_aud) {
            sh.bump(&spec.generator, "rejected", 1);
            sh.write_reject(&json!({"id": spec.id, "generator": spec.generator, "stage": "request", "error": e}));
            return Ok(());
        }
        // Dialogue must be the extracted lines, in order; keep the teacher's speakers.
        let dl = req["dialogue"].as_array().cloned().unwrap_or_default();
        let same = dl.len() == lines.len() && dl.iter().zip(&lines).all(|(d, l)| squash(d["line"].as_str().unwrap_or("")) == squash(l));
        if !same {
            req["dialogue"] = json!(lines.iter().enumerate().map(|(i, l)| json!({"speaker": dl.get(i).and_then(|d| d["speaker"].as_str()).unwrap_or("speaker"), "line": l})).collect::<Vec<_>>());
            sh.bump(&spec.generator, "dialogue_pinned", 1);
        }
        let fam = self.reg.family("minimax-h3").ok_or_else(|| anyhow!("family minimax-h3 missing"))?;
        let card = fam.card();
        let out = json!({"target_model": format!("minimax-h3/{mode}"), "format": "text", "prompt": prompt});
        let brief = Self::real_input(&req, &card, &mode, "brief", &req["brief"]);
        let rep = validate("C01", &brief, &out, self.reg);
        if !rep.ok {
            sh.bump(&spec.generator, "rejected", 1);
            sh.write_reject(&json!({"id": spec.id, "generator": spec.generator, "stage": "validate", "report": rep}));
            return Ok(());
        }
        let base_meta = json!({"family": "minimax-h3", "mode": mode, "source": "panel", "capture_id": x["capture_id"], "instance": x["instance"], "assessment": a, "warnings": rep.warnings, "teacher": author, "rendered": prompt});
        let variants = v["variants"].as_array().cloned().unwrap_or_default();
        if variants.is_empty() {
            sh.bump(&spec.generator, "rejected", 1);
            sh.write_reject(&json!({"id": spec.id, "generator": spec.generator, "stage": "variants", "error": "no user levels"}));
            return Ok(());
        }
        let target = json!({"family": "minimax-h3", "mode": mode, "output_format": "text"});
        let attach: Vec<Value> = variants
            .iter()
            .map(|vv| json!({"level": vv["level"], "user_text": vv["user_text"], "attachments": {"target": target, "references": req.get("references"), "dialogue": req.get("dialogue"), "constraints": req.get("constraints")}}))
            .collect();
        let is_offline = offline.is_some();
        let judged: HashMap<String, Value> = match offline {
            Some(j) => j,
            None => {
                let judge = fill(&self.tpl.get("C01_judge.md")?, &[("OUTPUT", prompt.clone()), ("VARIANTS", pretty(&json!(attach)))]);
                match self.ask_aux(&judge).await {
                    Ok(j) => j.get("results").and_then(Value::as_array).into_iter().flatten().filter_map(|r| Some((r.get("level")?.as_str()?.to_string(), r.clone()))).collect(),
                    Err(_) => HashMap::new(),
                }
            }
        };
        // When the judge rejects every level, the cause lies in the target itself (typically a
        // contradiction with its references): the whole spec is withdrawn, the brief included.
        let mut kept = vec![];
        for vv in &variants {
            let (Some(level), Some(text)) = (vv["level"].as_str(), vv.get("user_text")) else { continue };
            if !matches!(level, "novice" | "creator" | "director") || text.as_str().map(str::is_empty).unwrap_or(true) {
                continue;
            }
            let verdict = judged.get(level).cloned().unwrap_or(if is_offline { json!({"keep": true, "by": "author"}) } else { Value::Null });
            if verdict.get("keep").and_then(Value::as_bool) != Some(true) {
                sh.bump(&spec.generator, "variant_dropped", 1);
                sh.write_reject(&json!({"id": spec.id, "generator": spec.generator, "stage": "judge", "level": level, "user_text": text, "verdict": verdict}));
                continue;
            }
            kept.push((level.to_string(), text.clone(), verdict));
        }
        if kept.is_empty() {
            sh.bump(&spec.generator, "judge_withdrawn", 1);
            return Ok(());
        }
        sh.write_sample(&sample(spec, "brief", &brief, &out, base_meta.clone()));
        sh.bump(&spec.generator, "samples", 1);
        for (level, text, verdict) in kept {
            let input = Self::real_input(&req, &card, &mode, &level, &text);
            let mut meta = base_meta.clone();
            meta["judge"] = verdict;
            sh.write_sample(&sample(spec, &level, &input, &out, meta));
            sh.bump(&spec.generator, "samples", 1);
        }
        Ok(())
    }

    /// C01_user: a real user prompt (any proficiency) is the input; the teacher writes the
    /// professional six-section prompt, which must pass the validator (one repair pass).
    async fn user(&self, spec: &Spec, sh: &Shared) -> Result<()> {
        let content = self.task_content(spec)?;
        let t = self.teacher()?;
        let v = t.chat_content_json(&self.tpl.system, content, self.effort, self.max_tokens).await?;
        self.user_finish(spec, sh, v, &t.model(), false).await
    }

    /// Checks and sample writing for a C01_user answer; offline answers get no repair pass.
    async fn user_finish(&self, spec: &Spec, sh: &Shared, mut v: Value, author: &str, offline: bool) -> Result<()> {
        let x = &spec.extra;
        let user_text = x["prompt"].as_str().unwrap_or("").trim().to_string();
        let (mode, aspect, dur, n_pic, n_aud) = Self::real_facts(x);
        let a = v["assessment"].clone();
        if a["usable"].as_bool() != Some(true) {
            sh.bump(&spec.generator, "assess_dropped", 1);
            sh.write_reject(&json!({"id": spec.id, "generator": spec.generator, "stage": "assess", "assessment": a}));
            return Ok(());
        }
        let level = match a["level"].as_str() {
            Some(l @ ("novice" | "creator" | "director" | "technical")) => l.to_string(),
            _ => "creator".to_string(),
        };
        if let Err(e) = Self::pin_request(&mut v["request"], &aspect, dur, n_pic, n_aud) {
            sh.bump(&spec.generator, "rejected", 1);
            sh.write_reject(&json!({"id": spec.id, "generator": spec.generator, "stage": "request", "error": e}));
            return Ok(());
        }
        if v["output"].is_object() {
            v["output"]["target_model"] = json!(format!("minimax-h3/{mode}"));
            v["output"]["format"] = json!("text");
        }
        let fam = self.reg.family("minimax-h3").ok_or_else(|| anyhow!("family minimax-h3 missing"))?;
        let card = fam.card();
        let reg = self.reg;
        let ut = json!(user_text);
        let check = |w: &Value| validate("C01", &Self::real_input(&w["request"], &card, &mode, &level, &ut), &w["output"], reg);
        let (w, rep, repaired) = if offline {
            let rep = check(&v);
            (v, rep, false)
        } else {
            self.validated(false, v, check).await?
        };
        if !rep.ok {
            sh.bump(&spec.generator, "rejected", 1);
            sh.write_reject(&json!({"id": spec.id, "generator": spec.generator, "stage": "validate", "report": rep}));
            return Ok(());
        }
        if repaired {
            sh.bump(&spec.generator, "repaired", 1);
        }
        let input = Self::real_input(&w["request"], &card, &mode, &level, &ut);
        let meta = json!({"family": "minimax-h3", "mode": mode, "source": "panel_user", "capture_id": x["capture_id"], "instance": x["instance"], "assessment": a, "repaired": repaired, "warnings": rep.warnings, "teacher": author, "rendered": w["output"]["prompt"]});
        sh.write_sample(&sample(spec, &level, &input, &w["output"], meta));
        sh.bump(&spec.generator, "samples", 1);
        Ok(())
    }
}

pub fn compact_family(f: &FamilyDescriptor) -> Value {
    json!({
        "family": f.family,
        "modality": f.modality,
        "modes": f.modes.iter().map(|m| &m.id).collect::<Vec<_>>(),
        "variants": f.variants.iter().map(|v| json!({"id": v.id, "steps": v.steps, "via_lora": v.via_lora})).collect::<Vec<_>>(),
        "canvas": f.canvas,
        "compatible_lineages": f.adapters.compatible_lineages,
        "max_loras": f.adapters.max_loras,
        "license_class": f.license.class,
    })
}

fn license_ok(e: &RegistryEntry, license: &str) -> bool {
    license != "commercial" || e.license_class() != "non_commercial"
}

/// Candidate set for a C11 spec: compatible local models, LoRAs that fit,
/// plus distractors (other lineages, catalog-only, wrong task, licence).
fn c11_candidates(reg: &Registry, mode: &str, license: &str, r: &mut StdRng) -> Option<Vec<RegistryEntry>> {
    let models: Vec<&RegistryEntry> = reg.usable().filter(|e| e.kind == "model" && e.availability == "local" && e.compatible_tasks.iter().any(|t| t == mode)).collect();
    if !models.iter().any(|m| license_ok(m, license)) {
        return None;
    }
    let mut chosen: Vec<&RegistryEntry> = models.choose_multiple(r, models.len().min(5)).copied().collect();
    if !chosen.iter().any(|m| license_ok(m, license)) {
        chosen.push(models.iter().find(|m| license_ok(m, license)).unwrap());
    }
    let other_models: Vec<&RegistryEntry> = reg.usable().filter(|e| e.kind == "model" && e.availability == "local" && !e.compatible_tasks.iter().any(|t| t == mode)).collect();
    chosen.extend(other_models.choose_multiple(r, 2).copied());
    let fams: HashSet<String> = chosen.iter().filter(|m| m.compatible_tasks.iter().any(|t| t == mode)).map(|m| m.base_family.clone()).collect();
    let fits = |l: &RegistryEntry| chosen.iter().any(|m| reg.lora_fits(l, m) && fams.contains(&m.base_family));
    let loras: Vec<&RegistryEntry> = reg.usable().filter(|e| e.kind == "lora").collect();
    let local_fit: Vec<&RegistryEntry> = loras.iter().filter(|l| l.availability == "local" && fits(l)).copied().collect();
    let catalog_fit: Vec<&RegistryEntry> = loras.iter().filter(|l| l.availability == "catalog" && fits(l)).copied().collect();
    let other: Vec<&RegistryEntry> = loras.iter().filter(|l| !fits(l)).copied().collect();
    let mut out: Vec<RegistryEntry> = chosen.into_iter().cloned().collect();
    out.extend(local_fit.choose_multiple(r, 16).map(|e| (*e).clone()));
    out.extend(catalog_fit.choose_multiple(r, 8).map(|e| (*e).clone()));
    out.extend(other.choose_multiple(r, 5).map(|e| (*e).clone()));
    let mut seen = HashSet::new();
    out.retain(|e| seen.insert(e.id.clone()));
    out.shuffle(r);
    Some(out)
}

fn c12_registry(reg: &Registry, license: &str, r: &mut StdRng) -> Value {
    let models: Vec<Value> = reg
        .usable()
        .filter(|e| e.kind == "model" && e.availability == "local")
        .map(|e| json!({"id": e.id, "base_family": e.base_family, "variant": e.variant, "modes": e.compatible_tasks, "license_class": e.license_class()}))
        .collect();
    let local: Vec<&RegistryEntry> = reg.usable().filter(|e| e.kind == "lora" && e.availability == "local").collect();
    let mut loras: Vec<Value> = local
        .choose_multiple(r, local.len().min(36))
        .map(|e| json!({"id": e.id, "name": e.display_name, "lineage": e.lineage, "tasks": e.compatible_tasks, "classes": e.function_classes, "experts": e.experts, "trigger_words": e.trigger_words, "license_class": e.license_class()}))
        .collect();
    loras.sort_by(|a, b| a["lineage"].as_str().cmp(&b["lineage"].as_str()));
    json!({"license_requirement": license, "models": models, "loras": loras})
}

/// Run a dataset build. Returns final stats.
pub async fn run(ctx: Arc<Ctx>, job_id: String, ds_id: String, p: BuildParams, cancel: Arc<AtomicBool>) -> Result<Value> {
    let teacher = ctx.teacher.clone().ok_or_else(|| anyhow!("teacher is not configured"))?;
    let reg = ctx.registry();
    let dir = ctx.cfg.dir("datasets").join(&ds_id);
    std::fs::create_dir_all(&dir)?;
    let seeds_yaml = std::fs::read_to_string(ctx.cfg.repo_dir.join("cinema-datasets/seeds.yaml"))?;
    let mut specs = plan_specs(&p, &seeds_yaml, &reg)?;
    specs.extend(plan_real_specs(&p, &ctx.cfg.data_dir)?);
    std::fs::write(dir.join("params.json"), serde_json::to_vec_pretty(&p)?)?;
    std::fs::write(dir.join("registry_version.txt"), &reg.version)?;
    let done: HashSet<String> = std::fs::read_to_string(dir.join("done.txt")).unwrap_or_default().lines().map(String::from).collect();
    let open = |n: &str| std::fs::OpenOptions::new().create(true).append(true).open(dir.join(n));
    let sh = Arc::new(Shared {
        out: Mutex::new(open("samples.jsonl")?),
        rejects: Mutex::new(open("rejects.jsonl")?),
        done: Mutex::new(open("done.txt")?),
        stats: Mutex::new(load_stats(&dir)),
    });
    let tpl = Arc::new(Templates::load(&ctx.cfg.repo_dir, &ctx.cfg.data_dir)?);
    let total = specs.len();
    let todo: Vec<Spec> = specs.into_iter().filter(|s| !done.contains(&s.id)).collect();
    let already = total - todo.len();
    tracing::info!("dataset {ds_id}: {total} specs, {already} done, {} to run", todo.len());
    let progress = |sh: &Shared, finished: usize| {
        json!({"specs_total": total, "specs_done": finished, "by_generator": *sh.stats.lock().unwrap(), "teacher": teacher.usage.snapshot()})
    };
    let finished = Arc::new(std::sync::atomic::AtomicUsize::new(already));
    // Interleave generators so partial builds cover every task.
    let mut todo = todo;
    todo.sort_by_key(|s| (s.id.rsplit('-').next().unwrap_or("").to_string(), s.generator.clone()));
    let mut set = tokio::task::JoinSet::new();
    let limit = ctx.cfg.teacher.concurrency.max(1) * 2;
    let mut it = todo.into_iter();
    let mut last_report = std::time::Instant::now();
    loop {
        while set.len() < limit && !cancel.load(Ordering::Relaxed) {
            let Some(spec) = it.next() else { break };
            let (teacher, tpl, reg, sh, eff, fin) = (teacher.clone(), tpl.clone(), reg.clone(), sh.clone(), p.effort.clone(), finished.clone());
            let max_tokens = p.max_tokens;
            let data = ctx.cfg.data_dir.clone();
            set.spawn(async move {
                let g = Gen { t: Some(&teacher), tpl: &tpl, reg: &reg, effort: &eff, max_tokens, data: &data };
                let res = match spec.generator.as_str() {
                    "C01_h3" | "C01_generic" => g.c01(&spec, &sh).await,
                    "C01_real" => g.real(&spec, &sh).await,
                    "C01_user" => g.user(&spec, &sh).await,
                    "C11" => g.c11(&spec, &sh).await,
                    "C12" => g.c12(&spec, &sh).await,
                    _ => g.simple(&spec, &sh).await,
                };
                match res {
                    Ok(()) => {
                        sh.bump(&spec.generator, "specs_done", 1);
                        sh.mark_done(&spec.id);
                    }
                    Err(e) => {
                        sh.bump(&spec.generator, "errors", 1);
                        sh.write_reject(&json!({"spec": spec, "stage": "teacher", "error": e.to_string()}));
                        sh.mark_done(&spec.id);
                    }
                }
                fin.fetch_add(1, Ordering::Relaxed);
            });
        }
        if set.is_empty() {
            break;
        }
        let _ = tokio::time::timeout(std::time::Duration::from_secs(5), set.join_next()).await;
        if last_report.elapsed().as_secs() >= 10 {
            last_report = std::time::Instant::now();
            let pr = progress(&sh, finished.load(Ordering::Relaxed));
            save_stats(&dir, &sh);
            ctx.with_db(|c| crate::db::set_progress(c, &job_id, &pr));
        }
    }
    save_stats(&dir, &sh);
    let pr = progress(&sh, finished.load(Ordering::Relaxed));
    ctx.with_db(|c| crate::db::set_progress(c, &job_id, &pr));
    if cancel.load(Ordering::Relaxed) {
        return Err(anyhow!("cancelled"));
    }
    let stats = summarize(&dir)?;
    Ok(stats)
}

/// Real-prompt specs from a spec list (the format `plan_real_specs` reads), all of them.
pub fn load_real_specs(path: &Path) -> Result<Vec<Spec>> {
    let mut out = vec![];
    for line in std::fs::read_to_string(path)?.lines().filter(|l| !l.trim().is_empty()) {
        let v: Value = serde_json::from_str(line)?;
        let (Some(g), Some(id)) = (v["generator"].as_str(), v["id"].as_str()) else { continue };
        if !is_real_generator(g) {
            continue;
        }
        out.push(Spec {
            split: if v["split"] == "eval" { "eval".into() } else { "train".into() },
            id: id.to_string(),
            generator: g.to_string(),
            task: "C01".into(),
            seed: json!({}),
            extra: v["extra"].clone(),
        });
    }
    Ok(out)
}

/// Write the task text of each real-prompt spec to `<out>/<id>.md`, exactly as the teacher
/// would receive it (reference images are not part of the text).
pub fn render_tasks(reg: &Registry, repo: &Path, data: &Path, specs: &[Spec], out: &Path) -> Result<usize> {
    let tpl = Templates::load(repo, data)?;
    let g = Gen { t: None, tpl: &tpl, reg, effort: "high", max_tokens: 0, data };
    std::fs::create_dir_all(out)?;
    let mut n = 0;
    for s in specs {
        let content = g.task_content(s)?;
        let text = content.as_array().and_then(|a| a.first()).and_then(|p| p["text"].as_str()).unwrap_or("").to_string();
        std::fs::write(out.join(format!("{}.md", s.id)), text)?;
        n += 1;
    }
    Ok(n)
}

/// Offline demonstrations: answers written outside the console, one JSON object per line
/// ({"id": spec id, "answer": {...}, "judge": [{"level", "keep", "reason"}]?}), pass through
/// the same checks as teacher answers and are written to `dir` as a dataset directory.
pub async fn import_answers(reg: &Registry, repo: &Path, data: &Path, specs: &[Spec], answers: &Path, dir: &Path, author: &str) -> Result<Value> {
    let tpl = Templates::load(repo, data)?;
    let g = Gen { t: None, tpl: &tpl, reg, effort: "high", max_tokens: 0, data };
    std::fs::create_dir_all(dir)?;
    let open = |n: &str| std::fs::OpenOptions::new().create(true).write(true).truncate(true).open(dir.join(n));
    let sh = Shared { out: Mutex::new(open("samples.jsonl")?), rejects: Mutex::new(open("rejects.jsonl")?), done: Mutex::new(open("done.txt")?), stats: Mutex::new(BTreeMap::new()) };
    let mut by_id: HashMap<String, Value> = HashMap::new();
    for line in std::fs::read_to_string(answers)?.lines().filter(|l| !l.trim().is_empty()) {
        let v: Value = serde_json::from_str(line).map_err(|e| anyhow!("answers: {e}"))?;
        if let Some(id) = v["id"].as_str() {
            by_id.insert(id.to_string(), v);
        }
    }
    for s in specs {
        let Some(a) = by_id.get(&s.id) else { continue };
        let ans = a["answer"].clone();
        let res = match s.generator.as_str() {
            "C01_real" => {
                let judged: HashMap<String, Value> = a["judge"].as_array().into_iter().flatten().filter_map(|r| Some((r.get("level")?.as_str()?.to_string(), r.clone()))).collect();
                g.real_finish(s, &sh, ans, author, Some(judged)).await
            }
            "C01_user" => g.user_finish(s, &sh, ans, author, true).await,
            _ => continue,
        };
        match res {
            Ok(()) => sh.bump(&s.generator, "specs_done", 1),
            Err(e) => {
                sh.bump(&s.generator, "errors", 1);
                sh.write_reject(&json!({"id": s.id, "generator": s.generator, "stage": "answer", "error": e.to_string()}));
            }
        }
        sh.mark_done(&s.id);
    }
    save_stats(dir, &sh);
    let mut stats = summarize(dir)?;
    stats["build"] = json!(*sh.stats.lock().unwrap());
    Ok(stats)
}

fn load_stats(dir: &Path) -> BTreeMap<String, BTreeMap<String, u64>> {
    std::fs::read_to_string(dir.join("build_stats.json")).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

fn save_stats(dir: &Path, sh: &Shared) {
    let s = sh.stats.lock().unwrap().clone();
    let _ = std::fs::write(dir.join("build_stats.json"), serde_json::to_vec_pretty(&s).unwrap_or_default());
}

/// Counts of a dataset directory's samples by task, split and level.
pub fn summarize(dir: &Path) -> Result<Value> {
    let f = std::fs::read_to_string(dir.join("samples.jsonl")).unwrap_or_default();
    let mut by: BTreeMap<String, BTreeMap<String, u64>> = BTreeMap::new();
    let mut seen = HashSet::new();
    let (mut train, mut eval, mut chars) = (0u64, 0u64, 0u64);
    for line in f.lines() {
        let Ok(v) = serde_json::from_str::<Value>(line) else { continue };
        let id = v["id"].as_str().unwrap_or("").to_string();
        if !seen.insert(id) {
            continue;
        }
        let task = v["task"].as_str().unwrap_or("?").to_string();
        let split = v["split"].as_str().unwrap_or("train");
        *by.entry(task.clone()).or_default().entry(split.to_string()).or_default() += 1;
        if task == "C01" {
            *by.entry(task).or_default().entry(format!("level:{}", v["level"].as_str().unwrap_or(""))).or_default() += 1;
        }
        if split == "eval" { eval += 1 } else { train += 1 }
        chars += v["messages"].as_array().map(|m| m.iter().map(|x| x["content"].as_str().map(|s| s.chars().count()).unwrap_or(0) as u64).sum()).unwrap_or(0);
    }
    let rejects = std::fs::read_to_string(dir.join("rejects.jsonl")).map(|s| s.lines().count()).unwrap_or(0);
    Ok(json!({"train": train, "eval": eval, "by_task": by, "rejects": rejects, "chars": chars, "build": load_stats(dir)}))
}
