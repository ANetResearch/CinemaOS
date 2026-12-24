//! Registry construction from a local model library scan and public catalog
//! snapshots (docs/topics/registry.rst, "来源与离线同步").
//!
//! Inputs under `<data_dir>/registry-src/`:
//! - `models.tsv`   size<TAB>path relative to the library root (base models)
//! - `loras.tsv`    sha256<TAB>size<TAB>path relative to `loras/`
//! - `civitai-byhash.json`  {sha256: civitai metadata} for local LoRAs (optional)
//! - `civitai/*.json`       catalog snapshots per base model (optional)

use anyhow::{Context, Result};
use cinema_ir::family::{load_families, FamilyDescriptor};
use cinema_ir::registry::{Registry, RegistryEntry, WeightRange};
use regex::{Regex, RegexBuilder};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::path::Path;

#[derive(Deserialize)]
struct FamRule {
    #[serde(rename = "match")]
    pat: String,
    #[serde(rename = "type")]
    kind: String,
    family: String,
    #[serde(default)]
    modes: Vec<String>,
    #[serde(default)]
    variant: Option<String>,
    #[serde(default)]
    license: Option<String>,
}

#[derive(Deserialize)]
struct FnRule {
    #[serde(rename = "match")]
    pat: String,
    #[serde(default)]
    class: Option<String>,
    #[serde(default)]
    experts: Option<String>,
}

#[derive(Deserialize)]
struct Rules {
    exclude: Vec<String>,
    families: Vec<FamRule>,
    functions: Vec<FnRule>,
}

fn re(p: &str) -> Regex {
    RegexBuilder::new(p).case_insensitive(true).build().unwrap_or_else(|_| Regex::new("^$").unwrap())
}

pub fn slug(s: &str) -> String {
    let mut out = String::new();
    let mut dash = false;
    for c in s.to_lowercase().chars() {
        if c.is_ascii_alphanumeric() || c == '.' {
            out.push(c);
            dash = false;
        } else if !dash && !out.is_empty() {
            out.push('-');
            dash = true;
        }
    }
    let t = out.trim_matches('-').trim_end_matches(".safetensors").trim_end_matches(".gguf").to_string();
    t.replace(".safetensors", "").chars().take(64).collect::<String>().trim_matches('-').to_string()
}

/// Priority order and weight priors per function class (min, max, recommended).
pub const CLASS_PRIORS: [(&str, f64, f64, f64); 11] = [
    ("acceleration", 0.6, 1.2, 1.0),
    ("edit_tool", 0.6, 1.2, 1.0),
    ("identity", 0.5, 1.2, 0.9),
    ("slider", -2.0, 2.0, 1.0),
    ("motion_camera", 0.4, 1.2, 0.8),
    ("concept_action", 0.4, 1.2, 0.8),
    ("style", 0.3, 1.2, 0.8),
    ("realism_detail", 0.2, 1.0, 0.6),
    ("refine", 0.4, 1.0, 0.8),
    ("asset_helper", 0.5, 1.1, 0.9),
    ("transition", 0.5, 1.2, 0.9),
];

fn prior_range(classes: &[String]) -> (WeightRange, &'static str) {
    for (c, lo, hi, rec) in CLASS_PRIORS {
        if classes.iter().any(|x| x == c) {
            return (WeightRange { min: lo, max: hi, recommended: rec }, "class_prior");
        }
    }
    (WeightRange { min: 0.3, max: 1.2, recommended: 0.8 }, "class_prior")
}

/// Parse an author-recommended weight from a model card ("weight 0.8", "strength 0.6-0.9", "权重 0.7").
pub fn parse_weight(text: &str, slider: bool) -> Option<WeightRange> {
    let r = Regex::new(r"(?i)(?:weight|strength|权重|强度|lora scale)[^0-9\-]{0,16}(-?\d(?:\.\d{1,2})?)\s*(?:(?:-|~|–|to|至)\s*(-?\d(?:\.\d{1,2})?))?").ok()?;
    let c = r.captures(text)?;
    let a: f64 = c.get(1)?.as_str().parse().ok()?;
    let b: Option<f64> = c.get(2).and_then(|m| m.as_str().parse().ok());
    let (lo, hi) = match b {
        Some(b) if b > a => (a, b),
        _ => (a, a),
    };
    if !(-3.0..=3.0).contains(&lo) || !(-3.0..=3.0).contains(&hi) || hi == 0.0 {
        return None;
    }
    let rec = ((lo + hi) / 2.0 * 100.0).round() / 100.0;
    let min = if slider { -hi.abs().max(1.0) } else { (lo - 0.3).max(0.0) };
    let max = ((hi + 0.3) * 100.0).round() / 100.0;
    Some(WeightRange { min: (min * 100.0).round() / 100.0, max, recommended: rec })
}

fn tag_classes(tags: &[String], name: &str) -> Vec<String> {
    let mut v = HashSet::new();
    for t in tags {
        let t = t.to_lowercase();
        let c = match t.as_str() {
            "style" | "styles" | "anime" | "cinematic" | "film" | "movie" => Some("style"),
            "concept" | "poses" | "pose" | "action" | "clothing" | "background" | "buildings" | "objects" | "vehicle" | "animal" | "dance" | "emotion" => Some("concept_action"),
            "character" | "characters" | "identity" | "face" => Some("identity"),
            "tool" | "editing" | "image editing" | "consistency" | "outpainting" | "inpainting" | "img2img" => Some("edit_tool"),
            "slider" => Some("slider"),
            "photorealistic" | "realistic" | "realism" | "detail" | "detailer" | "enhancer" | "skin" | "hyperrealism" => Some("realism_detail"),
            "turbo" | "lightning" | "accelerator" | "distilled" | "lcm" | "hyper" => Some("acceleration"),
            "camera" | "camera control" | "motion" | "camera movement" => Some("motion_camera"),
            "upscale" | "upscaler" | "restore" | "refiner" => Some("refine"),
            "transition" | "transitions" => Some("transition"),
            "character design" | "character sheet" | "turnaround" | "reference sheet" => Some("asset_helper"),
            _ => None,
        };
        if let Some(c) = c {
            v.insert(c.to_string());
        }
    }
    let n = name.to_lowercase();
    if n.contains("turbo") || n.contains("lightning") || n.contains("step") && n.contains("lora") {
        v.insert("acceleration".into());
    }
    if n.contains("slider") {
        v.insert("slider".into());
    }
    let mut out: Vec<String> = v.into_iter().collect();
    out.sort();
    out
}

/// Map a Civitai base-model label to (family, lineage, modes).
pub fn civitai_base(label: &str) -> Option<(&'static str, &'static str, Vec<&'static str>)> {
    Some(match label {
        "MiniMax H3" => ("minimax-h3", "minimax-h3", vec!["fl2va", "ref2va", "hybrid"]),
        "MiniMax H3 Image" => ("minimax-h3-image", "minimax-h3-image", vec!["t2i", "edit"]),
        "ZImageTurbo" | "ZImageBase" => ("z-image", "z-image", vec!["t2i"]),
        "Krea 2" | "Krea 2 Turbo" => ("krea-2", "krea-2", vec!["t2i", "edit"]),
        "Qwen 2.1" | "Qwen 2.1 Turbo" | "Qwen 2" | "Qwen" => ("qwen-image", "qwen-image", vec!["t2i", "edit"]),
        "Flux.2 Klein 9B" | "Flux.2 Klein 9B-base" => ("flux2-klein", "flux2-klein", vec!["t2i", "edit"]),
        "Flux.2 Klein 4B" | "Flux.2 Klein 4B-base" => ("flux2-klein-4b", "flux2-klein-4b", vec!["t2i", "edit"]),
        "Flux.2 D" => ("flux2-dev", "flux2-dev", vec!["t2i", "edit"]),
        "Flux.1 D" | "Flux.1 Krea" => ("flux1", "flux1", vec!["t2i"]),
        "Flux.1 Kontext" => ("flux1-kontext", "flux1-kontext", vec!["edit"]),
        "Wan Video 2.2 I2V-A14B" => ("wan-2.2", "wan-2.2", vec!["i2v"]),
        "Wan Video 2.2 T2V-A14B" => ("wan-2.2", "wan-2.2", vec!["t2v"]),
        "Wan Video 2.2 TI2V-5B" => ("wan-2.2-5b", "wan-2.2-5b", vec!["t2v", "i2v"]),
        "Wan Video 14B i2v 720p" | "Wan Video 14B i2v 480p" => ("wan-2.1", "wan-2.1", vec!["i2v"]),
        "Wan Video 14B t2v" => ("wan-2.1", "wan-2.1", vec!["t2v"]),
        "LTXV 2.3" => ("ltx-2.3", "ltx-2.3", vec!["t2v", "i2v"]),
        "LTXV 2.5" => ("ltx-2.5", "ltx-2.5", vec!["t2v", "i2v"]),
        "MOSS Image" => ("moss-image", "moss-image", vec!["t2i"]),
        "Illustrious" | "SDXL 1.0" | "NoobAI" | "Pony" => ("sdxl", "sdxl", vec!["t2i", "i2i"]),
        "HiDream" => ("hidream", "hidream", vec!["t2i"]),
        "ACE Audio" => ("ace-step-1.5", "ace-step-1.5", vec!["text2music"]),
        "Ernie" => ("ernie-image", "ernie-image", vec!["t2i"]),
        "Boogu" => ("boogu-image", "boogu-image", vec!["t2i", "edit"]),
        _ => return None,
    })
}

fn civitai_license(v: &Value, fam: Option<&FamilyDescriptor>) -> Value {
    if let Some(f) = fam {
        if f.license.class == "non_commercial" {
            return json!({"class": "non_commercial", "note": "base model licence"});
        }
    }
    let acu: Vec<String> = match v.get("allow_commercial_use") {
        Some(Value::Array(a)) => a.iter().filter_map(|x| x.as_str().map(String::from)).collect(),
        Some(Value::String(s)) => vec![s.clone()],
        _ => vec![],
    };
    let class = if acu.iter().any(|x| x == "Sell" || x == "Image") {
        "commercial_ok"
    } else if acu.is_empty() || acu.iter().all(|x| x == "None") {
        "non_commercial"
    } else {
        "output_only"
    };
    json!({"class": class, "allow_commercial_use": acu, "allow_derivatives": v.get("allow_derivatives")})
}

pub fn build(data_dir: &Path, repo_dir: &Path) -> Result<(Registry, Value)> {
    let families = load_families(&std::fs::read_to_string(repo_dir.join("cinema-registry/families.yaml"))?)?;
    let rules: Rules = serde_yaml::from_str(&std::fs::read_to_string(repo_dir.join("cinema-registry/rules.yaml"))?)?;
    let fam_by: HashMap<String, FamilyDescriptor> = families.iter().map(|f| (f.family.clone(), f.clone())).collect();
    let exclude: Vec<Regex> = rules.exclude.iter().map(|p| re(p)).collect();
    let fam_rules: Vec<(Regex, &FamRule)> = rules.families.iter().map(|r| (re(&r.pat), r)).collect();
    let fn_rules: Vec<(Regex, &FnRule)> = rules.functions.iter().map(|r| (re(&r.pat), r)).collect();
    let src = data_dir.join("registry-src");
    let byhash: HashMap<String, Value> = std::fs::read_to_string(src.join("civitai-byhash.json"))
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();
    let mut entries: Vec<RegistryEntry> = vec![];
    let mut ids: HashSet<String> = HashSet::new();
    let mut uniq = |base: String| -> String {
        let mut id = base.clone();
        let mut n = 2;
        while !ids.insert(id.clone()) {
            id = format!("{base}-{n}");
            n += 1;
        }
        id
    };
    let excluded = |text: &str| exclude.iter().any(|r| r.is_match(text));

    // Base models.
    if let Ok(s) = std::fs::read_to_string(src.join("models.tsv")) {
        for line in s.lines() {
            let Some((size, path)) = line.split_once('\t') else { continue };
            let path = path.trim_start_matches("./");
            let Some((_, rule)) = fam_rules.iter().find(|(r, f)| f.kind == "model" && r.is_match(path)) else { continue };
            let fname = path.rsplit('/').next().unwrap_or(path);
            let fam = fam_by.get(&rule.family);
            let id = uniq(slug(fname));
            let bad = excluded(path);
            entries.push(RegistryEntry {
                id,
                kind: "model".into(),
                display_name: fname.trim_end_matches(".safetensors").to_string(),
                base_family: rule.family.clone(),
                lineage: fam.map(|f| f.lineage.clone()).unwrap_or(rule.family.clone()),
                variant: rule.variant.clone(),
                compatible_tasks: rule.modes.clone(),
                license: json!({"class": rule.license.clone().unwrap_or_else(|| fam.map(|f| f.license.class.clone()).unwrap_or("unknown".into()))}),
                experts: if rule.family == "wan-2.2" {
                    let l = fname.to_lowercase();
                    if l.contains("high_noise") { Some("high_noise".into()) } else if l.contains("low_noise") { Some("low_noise".into()) } else { None }
                } else { None },
                version: String::new(),
                file_size: size.parse().ok(),
                availability: "local".into(),
                status: if bad { "excluded".into() } else { "screened".into() },
                source: json!({"library": "local", "path": path, "classified_by": rule.pat}),
                ..Default::default()
            });
        }
    }

    // Local LoRAs.
    if let Ok(s) = std::fs::read_to_string(src.join("loras.tsv")) {
        for line in s.lines() {
            let f: Vec<&str> = line.split('\t').collect();
            if f.len() < 3 {
                continue;
            }
            let (sha, size, rel) = (f[0].to_lowercase(), f[1], f[2].trim_start_matches("./"));
            let path = format!("loras/{rel}");
            let fname = rel.rsplit('/').next().unwrap_or(rel).to_string();
            let civ = byhash.get(&sha);
            let mut family = fam_rules
                .iter()
                .find(|(r, fr)| fr.kind == "lora" && r.is_match(&path))
                .map(|(_, fr)| fr.family.clone())
                .unwrap_or_else(|| "unknown".into());
            let mut modes_hint: Vec<String> = vec![];
            if let Some((cf, _, cm)) = civ.and_then(|c| c.get("base_model")).and_then(Value::as_str).and_then(civitai_base) {
                family = cf.to_string();
                modes_hint = cm.iter().map(|s| s.to_string()).collect();
            }
            let fam = fam_by.get(&family);
            let mut classes: HashSet<String> = HashSet::new();
            let mut experts = None;
            for (r, fr) in &fn_rules {
                if r.is_match(&fname) || r.is_match(rel) {
                    if let Some(c) = &fr.class {
                        classes.insert(c.clone());
                    }
                    if let Some(e) = &fr.experts {
                        if family == "wan-2.2" {
                            experts = Some(e.clone());
                        }
                    }
                }
            }
            let tags: Vec<String> = civ
                .and_then(|c| c.get("tags"))
                .and_then(Value::as_array)
                .map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect())
                .unwrap_or_default();
            classes.extend(tag_classes(&tags, &fname));
            let mut classes: Vec<String> = classes.into_iter().collect();
            classes.sort();
            let lname = fname.to_lowercase();
            let mut tasks: Vec<String> = fam.map(|f| f.modes.iter().map(|m| m.id.clone()).collect()).unwrap_or_default();
            if !modes_hint.is_empty() {
                tasks = modes_hint.clone();
            }
            if family == "minimax-h3" {
                if lname.contains("fl2v") {
                    tasks = vec!["fl2va".into(), "hybrid".into()];
                } else if lname.contains("ref2v") || lname.contains("character_swap") {
                    tasks = vec!["ref2va".into(), "hybrid".into()];
                }
            }
            if family == "wan-2.2" || family == "wan-2.1" {
                if lname.contains("i2v") || lname.contains("inp") || lname.contains("svi") {
                    tasks = vec!["i2v".into()];
                } else if lname.contains("t2v") {
                    tasks = vec!["t2v".into()];
                }
            }
            let desc = civ.and_then(|c| c.get("description")).and_then(Value::as_str).unwrap_or("");
            let slider = classes.iter().any(|c| c == "slider");
            let (wr, wsrc) = match parse_weight(desc, slider) {
                Some(w) => (w, "model_card"),
                None => prior_range(&classes),
            };
            let trig: Vec<String> = civ
                .and_then(|c| c.get("trained_words"))
                .and_then(Value::as_array)
                .map(|a| a.iter().filter_map(|x| x.as_str().map(|s| s.trim().to_string())).filter(|s| !s.is_empty() && s.len() < 120).collect())
                .unwrap_or_default();
            let display = civ.and_then(|c| c.get("name")).and_then(Value::as_str).map(String::from).unwrap_or_else(|| fname.trim_end_matches(".safetensors").to_string());
            // The creator's NSFW flag excludes a model; the aggregated level of
            // community example images does not describe the LoRA's function.
            let nsfw = civ.and_then(|c| c.get("nsfw")).and_then(Value::as_bool) == Some(true);
            let bad = nsfw || excluded(&path) || excluded(&display) || tags.iter().any(|t| excluded(t)) || family == "unknown";
            entries.push(RegistryEntry {
                id: uniq(format!("lora-{}", slug(&fname))),
                kind: "lora".into(),
                display_name: display,
                lineage: fam.map(|f| f.lineage.clone()).unwrap_or(family.clone()),
                base_family: family.clone(),
                compatible_tasks: tasks,
                function_classes: classes,
                weight_range: Some(wr),
                trigger_words: trig,
                experts,
                license: civ.map(|c| civitai_license(c, fam)).unwrap_or_else(|| json!({"class": "unknown"})),
                version: civ.and_then(|c| c.get("version")).and_then(Value::as_str).unwrap_or("").to_string(),
                file_sha256: Some(sha),
                file_size: size.parse().ok(),
                availability: "local".into(),
                status: if bad { "excluded".into() } else { "screened".into() },
                source: json!({"library": "local", "path": path, "civitai": civ.map(|c| json!({"model_id": c.get("civitai_model_id"), "version_id": c.get("civitai_version_id"), "base_model": c.get("base_model")})), "weight_range_source": wsrc}),
                ..Default::default()
            });
        }
    }

    // Catalog LoRAs from public snapshots (metadata only).
    let mut catalog_n = 0usize;
    if let Ok(rd) = std::fs::read_dir(src.join("civitai")) {
        let mut files: Vec<_> = rd.filter_map(|e| e.ok()).map(|e| e.path()).filter(|p| p.extension().map(|x| x == "json").unwrap_or(false)).collect();
        files.sort();
        let local_hashes: HashSet<String> = entries.iter().filter_map(|e| e.file_sha256.clone()).collect();
        for p in files {
            let items: Vec<Value> = serde_json::from_str(&std::fs::read_to_string(&p)?).with_context(|| format!("{}", p.display()))?;
            for it in items {
                let Some(base) = it.get("base_model").and_then(Value::as_str) else { continue };
                let Some((family, lineage, modes)) = civitai_base(base) else { continue };
                if let Some(h) = it.get("sha256").and_then(Value::as_str) {
                    if local_hashes.contains(&h.to_lowercase()) {
                        continue;
                    }
                }
                let name = it.get("name").and_then(Value::as_str).unwrap_or("").to_string();
                let tags: Vec<String> = it.get("tags").and_then(Value::as_array).map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default();
                if excluded(&name) || tags.iter().any(|t| excluded(t)) {
                    continue;
                }
                let mut classes: HashSet<String> = tag_classes(&tags, &name).into_iter().collect();
                for (r, fr) in &fn_rules {
                    if r.is_match(&name) {
                        if let Some(c) = &fr.class {
                            classes.insert(c.clone());
                        }
                    }
                }
                let mut classes: Vec<String> = classes.into_iter().collect();
                classes.sort();
                if classes.is_empty() {
                    classes.push("style".into());
                }
                let desc = format!("{} {}", it.get("description").and_then(Value::as_str).unwrap_or(""), it.get("version_description").and_then(Value::as_str).unwrap_or(""));
                let slider = classes.iter().any(|c| c == "slider");
                let (wr, wsrc) = match parse_weight(&desc, slider) {
                    Some(w) => (w, "model_card"),
                    None => prior_range(&classes),
                };
                let lname = name.to_lowercase();
                let mut tasks: Vec<String> = modes.iter().map(|s| s.to_string()).collect();
                if family == "minimax-h3" {
                    if lname.contains("fl2v") && !lname.contains("ref2v") {
                        tasks = vec!["fl2va".into(), "hybrid".into()];
                    } else if lname.contains("ref2v") && !lname.contains("fl2v") {
                        tasks = vec!["ref2va".into(), "hybrid".into()];
                    }
                }
                let trig: Vec<String> = it.get("trained_words").and_then(Value::as_array).map(|a| a.iter().filter_map(|x| x.as_str().map(|s| s.trim().to_string())).filter(|s| !s.is_empty() && s.len() < 120).take(6).collect()).unwrap_or_default();
                let vid = it.get("civitai_version_id").and_then(Value::as_u64).unwrap_or(0);
                entries.push(RegistryEntry {
                    id: uniq(format!("civitai-{vid}-{}", slug(&name).chars().take(40).collect::<String>())),
                    kind: "lora".into(),
                    display_name: name,
                    base_family: family.into(),
                    lineage: lineage.into(),
                    compatible_tasks: tasks,
                    function_classes: classes,
                    weight_range: Some(wr),
                    trigger_words: trig,
                    license: civitai_license(&it, fam_by.get(family)),
                    version: it.get("version").and_then(Value::as_str).unwrap_or("").to_string(),
                    file_sha256: it.get("sha256").and_then(Value::as_str).map(|s| s.to_lowercase()),
                    availability: "catalog".into(),
                    status: "screened".into(),
                    source: json!({"library": "civitai", "model_id": it.get("civitai_model_id"), "version_id": vid, "base_model": base, "downloads": it.get("downloads"), "weight_range_source": wsrc}),
                    ..Default::default()
                });
                catalog_n += 1;
            }
        }
    }

    let version = chrono::Utc::now().format("%Y%m%d-%H%M%S").to_string();
    let reg = Registry::new(version, families, entries);
    let mut by_family: HashMap<String, (usize, usize, usize)> = HashMap::new();
    for e in &reg.entries {
        let x = by_family.entry(e.base_family.clone()).or_default();
        if e.kind == "model" {
            x.0 += 1;
        } else if e.availability == "local" {
            x.1 += 1;
        } else {
            x.2 += 1;
        }
    }
    let stats = json!({
        "version": reg.version,
        "entries": reg.entries.len(),
        "models_local": reg.entries.iter().filter(|e| e.kind == "model").count(),
        "loras_local": reg.entries.iter().filter(|e| e.kind == "lora" && e.availability == "local").count(),
        "loras_catalog": catalog_n,
        "excluded": reg.entries.iter().filter(|e| e.status == "excluded").count(),
        "by_family": by_family.iter().map(|(k, v)| (k.clone(), json!({"models": v.0, "loras_local": v.1, "loras_catalog": v.2}))).collect::<serde_json::Map<String, Value>>(),
    });
    Ok((reg, stats))
}
