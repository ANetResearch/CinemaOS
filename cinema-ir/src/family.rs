//! Model family descriptors (docs/topics/ecosystem.rst).

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ModeSpec {
    pub id: String,
    #[serde(default)]
    pub inputs: Vec<String>,
    #[serde(default)]
    pub max_refs: Option<u32>,
    #[serde(default)]
    pub joint_audio: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct VariantSpec {
    pub id: String,
    #[serde(default)]
    pub steps: Option<u32>,
    #[serde(default)]
    pub cfg: Option<f64>,
    /// The variant is reached by adding an acceleration LoRA to the standard model.
    #[serde(default)]
    pub via_lora: bool,
    #[serde(default)]
    pub experts: Vec<String>,
    /// Values are priors that still await measurement.
    #[serde(default)]
    pub prior: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct DurationRange {
    pub min: f64,
    pub max: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct CanvasSpec {
    #[serde(default)]
    pub aspect_ratios: Vec<String>,
    #[serde(default)]
    pub resolutions: Vec<String>,
    #[serde(default)]
    pub fps: Option<f64>,
    #[serde(default)]
    pub duration_sec: Option<DurationRange>,
    #[serde(default)]
    pub frame_rule: Option<String>,
    #[serde(default)]
    pub multiple_of: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct DialectSpec {
    #[serde(default)]
    pub style: String,
    #[serde(default)]
    pub schema: Option<String>,
    #[serde(default)]
    pub negative_prompt: Option<String>,
    #[serde(default)]
    pub languages: Value,
    #[serde(default)]
    pub text_rendering: Option<String>,
    #[serde(default)]
    pub max_tokens: Option<u32>,
    #[serde(default)]
    pub notes: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct AdapterSpec {
    #[serde(default)]
    pub formats: Vec<String>,
    #[serde(default)]
    pub compatible_lineages: Vec<String>,
    #[serde(default)]
    pub experts: Value,
    #[serde(default)]
    pub max_loras: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct LicenseSpec {
    #[serde(default)]
    pub class: String,
    #[serde(default)]
    pub note: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct FamilyDescriptor {
    pub family: String,
    pub display_name: String,
    pub lineage: String,
    pub modality: String,
    #[serde(default)]
    pub tier: String,
    #[serde(default)]
    pub verified: bool,
    #[serde(default)]
    pub modes: Vec<ModeSpec>,
    #[serde(default)]
    pub variants: Vec<VariantSpec>,
    #[serde(default)]
    pub canvas: CanvasSpec,
    #[serde(default)]
    pub prompt_dialect: DialectSpec,
    #[serde(default)]
    pub adapters: AdapterSpec,
    #[serde(default)]
    pub license: LicenseSpec,
    #[serde(default)]
    pub compiler: String,
}

impl FamilyDescriptor {
    pub fn mode(&self, id: &str) -> Option<&ModeSpec> {
        self.modes.iter().find(|m| m.id == id)
    }

    pub fn variant(&self, id: &str) -> Option<&VariantSpec> {
        self.variants.iter().find(|v| v.id == id)
    }

    pub fn accepts_lineage(&self, lineage: &str) -> bool {
        lineage == self.lineage || self.adapters.compatible_lineages.iter().any(|l| l == lineage)
    }

    pub fn is_structured_h3(&self) -> bool {
        self.prompt_dialect.style == "structured_six_section"
    }

    /// Short card passed to Cinema-9B as context (dialect conditioning).
    pub fn card(&self) -> Value {
        json!({
            "family": self.family,
            "display_name": self.display_name,
            "modality": self.modality,
            "modes": self.modes.iter().map(|m| json!({"id": m.id, "inputs": m.inputs, "max_refs": m.max_refs, "joint_audio": m.joint_audio})).collect::<Vec<_>>(),
            "canvas": self.canvas,
            "prompt_dialect": {
                "style": self.prompt_dialect.style,
                "negative_prompt": self.prompt_dialect.negative_prompt,
                "languages": self.prompt_dialect.languages,
                "text_rendering": self.prompt_dialect.text_rendering,
                "max_tokens": self.prompt_dialect.max_tokens,
                "notes": self.prompt_dialect.notes,
            },
            "max_loras": self.adapters.max_loras,
            "license_class": self.license.class,
        })
    }
}

pub fn load_families(yaml: &str) -> Result<Vec<FamilyDescriptor>, serde_yaml::Error> {
    serde_yaml::from_str(yaml)
}

/// Frame count for a duration under a frame rule such as `17k+5` or `4k+1`.
/// The count is the nearest frame count at or above `round(seconds * fps)`
/// that satisfies the rule.
pub fn frames_for(seconds: f64, fps: f64, rule: Option<&str>) -> u32 {
    let n = ((seconds.max(0.1)) * fps.max(1.0)).round().max(1.0) as u32;
    let Some(rule) = rule else { return n };
    let Some((k, c)) = parse_rule(rule) else { return n };
    let n = n.max(c);
    let rem = (n + k - (c % k)) % k; // (n - c) mod k
    if rem == 0 { n } else { n + (k - rem) }
}

pub fn frames_legal(frames: u32, rule: Option<&str>) -> bool {
    match rule.and_then(parse_rule) {
        Some((k, c)) => frames >= c && (frames - c) % k == 0,
        None => true,
    }
}

fn parse_rule(rule: &str) -> Option<(u32, u32)> {
    let r = rule.replace(' ', "");
    let (a, b) = r.split_once("k+")?;
    Some((a.parse().ok()?, b.parse().ok()?))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn h3_frames() {
        // Director node: 5 s at 24 fps -> 124 frames.
        assert_eq!(frames_for(5.0, 24.0, Some("17k+5")), 124);
        assert!(frames_legal(124, Some("17k+5")));
        assert_eq!(frames_for(5.0, 16.0, Some("4k+1")), 81);
    }
}
