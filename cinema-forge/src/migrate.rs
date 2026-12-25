//! Migration of an existing dataset to the current task protocol.
//!
//! C12 plans lose the model-written execution graph: dependencies that the
//! compiler derives (data dependencies and the stage gate) are dropped, and the
//! remaining same-stage orderings become each recipe's `after` list. Messages are
//! rebuilt with the current protocol, family cards are refreshed from the
//! registry, and every sample is validated again; samples that fail are written
//! to rejects.jsonl.

use crate::builder::{compact_family, summarize};
use anyhow::{anyhow, Result};
use cinema_ir::compile::{resolve_plan, resolve_selection};
use cinema_ir::registry::Registry;
use cinema_ir::validate::validate;
use cinema_ir::{user_message, SYSTEM_PROMPT};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::Write;
use std::path::Path;

pub struct Options {
    /// Families whose C01 samples are dropped (for example after a descriptor correction).
    pub drop_c01_families: Vec<String>,
}

/// Convert a C12 plan to the compiled-graph protocol.
pub fn migrate_c12_plan(plan: &Value) -> Value {
    let mut p = plan.clone();
    let Some(graph) = p.get("execution_graph").cloned() else { return p };
    if let Some(o) = p.as_object_mut() {
        o.remove("execution_graph");
    }
    let stages: Vec<String> = p["stages"].as_array().into_iter().flatten().filter_map(|s| s["stage"].as_str().map(String::from)).collect();
    let recipes = p["recipes"].as_array().cloned().unwrap_or_default();
    let stage_of: HashMap<String, Option<usize>> = recipes
        .iter()
        .map(|r| (r["recipe_id"].as_str().unwrap_or("").to_string(), r["stage"].as_str().and_then(|s| stages.iter().position(|x| x == s))))
        .collect();
    let producer: HashMap<String, String> = recipes
        .iter()
        .flat_map(|r| r["outputs"].as_array().into_iter().flatten().filter_map(|o| o.as_str().map(|o| (o.to_string(), r["recipe_id"].as_str().unwrap_or("").to_string()))).collect::<Vec<_>>())
        .collect();
    let node_recipe: HashMap<String, String> = graph["nodes"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|n| Some((n["node_id"].as_str()?.to_string(), n["recipe_id"].as_str()?.to_string())))
        .collect();
    let mut after: HashMap<String, Vec<String>> = HashMap::new();
    for n in graph["nodes"].as_array().into_iter().flatten() {
        let Some(rid) = n["recipe_id"].as_str() else { continue };
        let r = recipes.iter().find(|r| r["recipe_id"] == rid);
        let data: HashSet<String> = r
            .map(|r| r["inputs"].as_array().into_iter().flatten().filter_map(|i| producer.get(i.as_str()?).cloned()).collect())
            .unwrap_or_default();
        let me = stage_of.get(rid).copied().flatten();
        let mut a = vec![];
        for d in n["depends_on"].as_array().into_iter().flatten().filter_map(Value::as_str) {
            let Some(dr) = node_recipe.get(d) else { continue };
            if data.contains(dr) || dr == rid {
                continue;
            }
            let theirs = stage_of.get(dr).copied().flatten();
            // Dependencies on earlier stages are implied by the stage gate.
            if matches!((theirs, me), (Some(x), Some(y)) if x < y) {
                continue;
            }
            if !a.contains(dr) {
                a.push(dr.clone());
            }
        }
        a.sort();
        after.insert(rid.to_string(), a);
    }
    if let Some(rs) = p["recipes"].as_array_mut() {
        for r in rs.iter_mut() {
            let id = r["recipe_id"].as_str().unwrap_or("").to_string();
            r["after"] = json!(after.remove(&id).unwrap_or_default());
        }
    }
    p
}

pub fn run(from: &Path, to: &Path, reg: &Registry, opt: &Options) -> Result<Value> {
    let src = std::fs::read_to_string(from.join("samples.jsonl")).map_err(|e| anyhow!("{}: {e}", from.display()))?;
    std::fs::create_dir_all(to)?;
    let mut out = std::fs::File::create(to.join("samples.jsonl"))?;
    let mut rej = std::fs::File::create(to.join("rejects.jsonl"))?;
    let mut counts: BTreeMap<String, BTreeMap<&str, u64>> = BTreeMap::new();
    for line in src.lines() {
        let Ok(mut s) = serde_json::from_str::<Value>(line) else { continue };
        let task = s["task"].as_str().unwrap_or("").to_string();
        let generator = s["generator"].as_str().unwrap_or("").to_string();
        let c = counts.entry(generator.clone()).or_default();
        *c.entry("read").or_default() += 1;
        if task == "C01" {
            let fam = s["meta"]["family"].as_str().unwrap_or("");
            if opt.drop_c01_families.iter().any(|f| f == fam) {
                *c.entry("dropped_family").or_default() += 1;
                continue;
            }
            if let Some(f) = reg.family(fam) {
                s["input"]["family_card"] = compact_family(f);
            }
        }
        if task == "C12" {
            s["output"] = migrate_c12_plan(&s["output"]);
        }
        if task == "C11" || task == "C12" {
            if let Some(fs) = s["input"]["families"].as_array().cloned() {
                let fresh: Vec<Value> = fs
                    .iter()
                    .map(|f| f["family"].as_str().and_then(|id| reg.family(id)).map(compact_family).unwrap_or_else(|| f.clone()))
                    .collect();
                s["input"]["families"] = json!(fresh);
            }
        }
        let rep = validate(&task, &s["input"], &s["output"], reg);
        if !rep.ok {
            *c.entry("rejected").or_default() += 1;
            writeln!(rej, "{}", json!({"id": s["id"], "stage": "migrate", "report": rep}))?;
            continue;
        }
        s["messages"] = json!([
            {"role": "system", "content": SYSTEM_PROMPT},
            {"role": "user", "content": user_message(&task, &s["input"])},
            {"role": "assistant", "content": serde_json::to_string(&s["output"])?},
        ]);
        s["meta"]["warnings"] = json!(rep.warnings);
        s["meta"]["migrated_from"] = json!(from.file_name().and_then(|x| x.to_str()));
        match task.as_str() {
            "C01" if generator == "C01_h3" => s["meta"]["rendered"] = json!(cinema_ir::h3::render(&s["output"]).ok()),
            "C11" => s["meta"]["resolved"] = resolve_selection(&s["output"], &s["input"]["need"], reg),
            "C12" => s["meta"]["resolved"] = resolve_plan(&s["output"], reg),
            _ => {}
        }
        writeln!(out, "{}", serde_json::to_string(&s)?)?;
        *c.entry("written").or_default() += 1;
    }
    let mut stats = summarize(to)?;
    stats["migrate"] = json!(counts);
    std::fs::write(to.join("build_stats.json"), serde_json::to_vec_pretty(&stats)?)?;
    Ok(stats)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn c12_after() {
        let plan = json!({
            "stages": [{"stage": "S01"}, {"stage": "S02"}],
            "recipes": [
                {"recipe_id": "R01", "stage": "S01", "inputs": [], "outputs": ["R01.out"]},
                {"recipe_id": "R02", "stage": "S02", "inputs": ["R01.out"], "outputs": ["R02.out"]},
                {"recipe_id": "R03", "stage": "S02", "inputs": [], "outputs": ["R03.out"]}
            ],
            "execution_graph": {"nodes": [
                {"node_id": "N01", "recipe_id": "R01", "depends_on": []},
                {"node_id": "N02", "recipe_id": "R02", "depends_on": ["N01"]},
                {"node_id": "N03", "recipe_id": "R03", "depends_on": ["N01", "N02"]}
            ]}
        });
        let m = migrate_c12_plan(&plan);
        assert!(m.get("execution_graph").is_none());
        assert_eq!(m["recipes"][1]["after"], json!([]));
        assert_eq!(m["recipes"][2]["after"], json!(["R02"]));
    }
}
