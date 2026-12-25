//! Deterministic resolution of Cinema-9B decisions into executable values:
//! LoRA strengths become weights from the registry's weight_range, and
//! sampling and canvas values come from the family descriptor. Values that
//! the descriptor does not fix stay null ("use the template default").

use crate::family::frames_for;
use crate::registry::{Registry, WeightRange};
use serde_json::{json, Value};

pub fn strength_to_weight(strength: &str, wr: &WeightRange) -> f64 {
    let w = match strength {
        "low" => (wr.min.max(0.0).min(wr.recommended) + wr.recommended) / 2.0,
        "high" => (wr.recommended + wr.max) / 2.0,
        _ => wr.recommended,
    };
    (w * 100.0).round() / 100.0
}

fn accel_steps(name: &str) -> Option<u32> {
    let n = name.to_lowercase();
    for (k, v) in [("4step", 4), ("4-step", 4), ("4steps", 4), ("8step", 8), ("8-step", 8), ("8steps", 8), ("2step", 2)] {
        if n.contains(k) {
            return Some(v);
        }
    }
    None
}

/// Resolve a C11 selection. `need` carries aspect_ratio, resolution and duration_sec.
pub fn resolve_selection(sel: &Value, need: &Value, reg: &Registry) -> Value {
    let model_id = sel.get("base_model").and_then(Value::as_str).unwrap_or("");
    let model = reg.get(model_id);
    let fam = model.and_then(|m| reg.family(&m.base_family));
    let mut loras = vec![];
    let mut accel: Option<u32> = None;
    for l in sel.get("loras").and_then(Value::as_array).into_iter().flatten() {
        let id = l.get("id").and_then(Value::as_str).unwrap_or("");
        let strength = l.get("strength").and_then(Value::as_str).unwrap_or("recommended");
        let e = reg.get(id);
        let weight = e.and_then(|e| e.weight_range.as_ref()).map(|wr| strength_to_weight(strength, wr));
        if let Some(e) = e {
            if e.function_classes.iter().any(|c| c == "acceleration") {
                accel = accel.or(accel_steps(&e.display_name)).or(accel_steps(id));
            }
        }
        loras.push(json!({
            "id": id,
            "strength": strength,
            "weight": weight,
            "experts": e.and_then(|e| e.experts.clone()),
            "trigger_words": e.map(|e| e.trigger_words.clone()).unwrap_or_default(),
        }));
    }
    let variant_id = model.and_then(|m| m.variant.clone());
    let mut steps = None;
    let mut cfg = None;
    let mut variant_used = variant_id.clone();
    if let Some(f) = fam {
        if let Some(s) = accel {
            if let Some(v) = f.variants.iter().find(|v| v.via_lora && v.steps == Some(s)) {
                steps = v.steps;
                cfg = v.cfg;
                variant_used = Some(v.id.clone());
            } else {
                steps = Some(s);
            }
        } else if let Some(v) = variant_id.as_deref().and_then(|v| f.variant(v)) {
            steps = v.steps;
            cfg = v.cfg;
        }
    }
    let dur = need.get("duration_sec").and_then(Value::as_f64);
    let fps = fam.and_then(|f| f.canvas.fps);
    let frames = match (dur, fps) {
        (Some(d), Some(fp)) => Some(frames_for(d, fp, fam.and_then(|f| f.canvas.frame_rule.as_deref()))),
        _ => None,
    };
    // Trigger words of the chosen LoRAs are inserted by the compiler, in LoRA order.
    let mut triggers: Vec<String> = vec![];
    for l in &loras {
        for t in l["trigger_words"].as_array().into_iter().flatten().filter_map(Value::as_str) {
            if !triggers.iter().any(|x| x == t) {
                triggers.push(t.to_string());
            }
        }
    }
    json!({
        "base_model": model_id,
        "prompt_triggers": triggers,
        "family": model.map(|m| m.base_family.clone()),
        "task_mode": sel.get("task_mode"),
        "variant": variant_used,
        "loras": loras,
        "sampling": {"steps": steps, "cfg": cfg},
        "canvas": {
            "aspect_ratio": need.get("aspect_ratio"),
            "resolution": need.get("resolution"),
            "duration_sec": dur,
            "fps": fps,
            "frames": frames,
        },
    })
}

/// How stage order turns into execution dependencies.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GatePolicy {
    /// A recipe waits for every recipe of the previous declared stage (review before
    /// the next, more expensive stage). This is the default.
    StageBarrier,
    /// Only data dependencies and explicit `after` orderings.
    DataOnly,
}

/// Compile the execution graph of a C12 plan.
///
/// The model writes recipes with `inputs`/`outputs` and, where inputs and outputs
/// cannot express it, an `after` list of recipes that must finish first. The graph
/// is derived from them: one node per recipe, edges from data dependencies, from
/// `after` and from the gate policy over the declared stage order. Errors (unknown
/// producers or recipes, data flowing from a later stage, cycles) are returned
/// instead of a graph.
pub fn compile_graph(plan: &Value, policy: GatePolicy) -> Result<Value, Vec<String>> {
    use std::collections::{BTreeSet, HashMap};
    let recipes: Vec<&Value> = plan.get("recipes").and_then(Value::as_array).map(|a| a.iter().collect()).unwrap_or_default();
    let stages: Vec<String> = plan
        .get("stages")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|s| s.get("stage").and_then(Value::as_str).map(String::from))
        .collect();
    let stage_ix = |s: &str| stages.iter().position(|x| x == s);
    let shot_ids: Vec<String> = plan
        .get("shots")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|s| s.get("shot_id").and_then(Value::as_str).map(String::from))
        .collect();
    // Inputs that are not recipe outputs: assets, external references and plan fields.
    let external = |i: &str| {
        ["asset:", "ref:", "cas:", "plan.", "request."].iter().any(|p| i.starts_with(p))
            || shot_ids.iter().any(|s| i == s || i.strip_prefix(s.as_str()).is_some_and(|r| r.starts_with('.')))
    };
    let id_of = |r: &Value| r.get("recipe_id").and_then(Value::as_str).unwrap_or("").to_string();
    let mut errs = vec![];
    let mut producer: HashMap<String, String> = HashMap::new();
    let mut ids: Vec<String> = vec![];
    for r in &recipes {
        let id = id_of(r);
        if id.is_empty() || ids.contains(&id) {
            errs.push(format!("recipe_id {:?} is missing or duplicated", id));
            continue;
        }
        ids.push(id.clone());
        for o in r.get("outputs").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str) {
            if let Some(prev) = producer.insert(o.to_string(), id.clone()) {
                errs.push(format!("output {o} is produced by both {prev} and {id}"));
            }
        }
    }
    if !errs.is_empty() {
        return Err(errs);
    }
    let stage_of: HashMap<String, Option<usize>> = recipes.iter().map(|r| (id_of(r), r.get("stage").and_then(Value::as_str).and_then(stage_ix))).collect();
    let mut deps: HashMap<String, (BTreeSet<String>, BTreeSet<String>, BTreeSet<String>)> = HashMap::new();
    for r in &recipes {
        let id = id_of(r);
        let me = stage_of[&id];
        let (mut data, mut after, mut gate) = (BTreeSet::new(), BTreeSet::new(), BTreeSet::new());
        for i in r.get("inputs").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str) {
            match producer.get(i) {
                Some(p) if p == &id => errs.push(format!("{id} consumes its own output {i}")),
                Some(p) => {
                    if let (Some(a), Some(b)) = (stage_of[p], me) {
                        if a > b {
                            errs.push(format!("{id} ({}) consumes {i} from the later stage {}", stages[b], stages[a]));
                        }
                    }
                    data.insert(p.clone());
                }
                None if external(i) => {}
                None => errs.push(format!("{id}: input {i} is neither a recipe output, an asset nor a plan reference")),
            }
        }
        for a in r.get("after").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str) {
            if a == id {
                errs.push(format!("{id} lists itself in after"));
            } else if !ids.iter().any(|x| x == a) {
                errs.push(format!("{id}: after refers to unknown recipe {a}"));
            } else {
                after.insert(a.to_string());
            }
        }
        if policy == GatePolicy::StageBarrier {
            if let Some(b) = me {
                // The nearest earlier declared stage that has recipes gates this one.
                if let Some(prev) = (0..b).rev().find(|k| stage_of.values().any(|s| *s == Some(*k))) {
                    for (other, s) in &stage_of {
                        if *s == Some(prev) {
                            gate.insert(other.clone());
                        }
                    }
                }
            }
        }
        deps.insert(id, (data, after, gate));
    }
    // Cycle check (Kahn) over the union of edges.
    let mut indeg: HashMap<&str, usize> = ids.iter().map(|i| (i.as_str(), 0)).collect();
    for (id, (d, a, g)) in &deps {
        let n = d.union(a).cloned().collect::<BTreeSet<_>>().union(g).count();
        indeg.insert(id.as_str(), n);
    }
    let mut ready: Vec<String> = ids.iter().filter(|i| indeg[i.as_str()] == 0).cloned().collect();
    let mut seen = 0;
    while let Some(n) = ready.pop() {
        seen += 1;
        for (id, (d, a, g)) in &deps {
            if d.contains(&n) || a.contains(&n) || g.contains(&n) {
                let e = indeg.get_mut(id.as_str()).unwrap();
                *e -= 1;
                if *e == 0 {
                    ready.push(id.clone());
                }
            }
        }
    }
    if seen < ids.len() {
        errs.push("the compiled execution graph contains a cycle".into());
    }
    if !errs.is_empty() {
        return Err(errs);
    }
    let nodes: Vec<Value> = ids
        .iter()
        .map(|id| {
            let (d, a, g) = &deps[id];
            let all: BTreeSet<&String> = d.iter().chain(a.iter()).chain(g.iter()).collect();
            json!({"node_id": id, "recipe_id": id, "depends_on": all, "edges": {"data": d, "after": a, "gate": g}})
        })
        .collect();
    let policy_name = match policy {
        GatePolicy::StageBarrier => "stage_barrier",
        GatePolicy::DataOnly => "data_only",
    };
    Ok(json!({"policy": policy_name, "stages": stages, "nodes": nodes}))
}

/// Resolve every recipe of a C12 plan and compile its execution graph.
pub fn resolve_plan(plan: &Value, reg: &Registry) -> Value {
    let mut out = vec![];
    for rc in plan.get("recipes").and_then(Value::as_array).into_iter().flatten() {
        let need = rc.get("params").cloned().unwrap_or(json!({}));
        let sel = json!({"base_model": rc.get("model"), "task_mode": rc.get("task_mode"), "loras": rc.get("loras")});
        let mut v = resolve_selection(&sel, &need, reg);
        v["recipe_id"] = rc.get("recipe_id").cloned().unwrap_or(Value::Null);
        v["capability"] = rc.get("capability").cloned().unwrap_or(Value::Null);
        out.push(v);
    }
    let graph = match compile_graph(plan, GatePolicy::StageBarrier) {
        Ok(g) => g,
        Err(e) => json!({"errors": e}),
    };
    json!({"recipes": out, "execution_graph": graph})
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn graph() {
        let plan = json!({
            "stages": [{"stage": "S01"}, {"stage": "S02"}, {"stage": "S03"}],
            "recipes": [
                {"recipe_id": "R01", "stage": "S01", "inputs": ["asset:a"], "outputs": ["R01.out"]},
                {"recipe_id": "R02", "stage": "S01", "inputs": [], "outputs": ["R02.out"]},
                {"recipe_id": "R03", "stage": "S02", "inputs": ["R01.out"], "outputs": ["R03.out"]},
                {"recipe_id": "R04", "stage": "S03", "inputs": ["R03.out"], "outputs": ["R04.out"]},
                {"recipe_id": "R05", "stage": "S03", "inputs": ["R03.out"], "outputs": ["R05.out"], "after": ["R04"]}
            ]
        });
        let g = compile_graph(&plan, GatePolicy::StageBarrier).unwrap();
        let n = |id: &str| g["nodes"].as_array().unwrap().iter().find(|x| x["recipe_id"] == id).unwrap().clone();
        assert_eq!(n("R03")["depends_on"], json!(["R01", "R02"]));
        assert_eq!(n("R05")["depends_on"], json!(["R03", "R04"]));
        let d = compile_graph(&plan, GatePolicy::DataOnly).unwrap();
        assert_eq!(d["nodes"][2]["depends_on"], json!(["R01"]));
        let mut bad = plan.clone();
        bad["recipes"][0]["inputs"] = json!(["R04.out"]);
        assert!(compile_graph(&bad, GatePolicy::DataOnly).unwrap_err().iter().any(|e| e.contains("later stage")));
        let mut cyc = plan.clone();
        cyc["recipes"][3]["after"] = json!(["R05"]);
        assert!(compile_graph(&cyc, GatePolicy::DataOnly).unwrap_err().iter().any(|e| e.contains("cycle")));
    }

    #[test]
    fn weights() {
        let wr = WeightRange { min: 0.4, max: 1.2, recommended: 0.8 };
        assert_eq!(strength_to_weight("recommended", &wr), 0.8);
        assert_eq!(strength_to_weight("high", &wr), 1.0);
        assert_eq!(strength_to_weight("low", &wr), 0.6);
    }
}
