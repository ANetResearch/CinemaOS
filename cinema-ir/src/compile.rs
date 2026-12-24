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

/// Resolve every recipe of a C12 plan.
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
    json!({"recipes": out})
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn weights() {
        let wr = WeightRange { min: 0.4, max: 1.2, recommended: 0.8 };
        assert_eq!(strength_to_weight("recommended", &wr), 0.8);
        assert_eq!(strength_to_weight("high", &wr), 1.0);
        assert_eq!(strength_to_weight("low", &wr), 0.6);
    }
}
