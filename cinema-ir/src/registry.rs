//! Registry protocol (docs/topics/registry.rst).

use crate::family::FamilyDescriptor;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
pub struct WeightRange {
    pub min: f64,
    pub max: f64,
    pub recommended: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct RegistryEntry {
    pub id: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub display_name: String,
    pub base_family: String,
    pub lineage: String,
    #[serde(default)]
    pub variant: Option<String>,
    #[serde(default)]
    pub capabilities: Vec<String>,
    #[serde(default)]
    pub compatible_tasks: Vec<String>,
    #[serde(default)]
    pub function_classes: Vec<String>,
    #[serde(default)]
    pub weight_range: Option<WeightRange>,
    #[serde(default)]
    pub trigger_words: Vec<String>,
    #[serde(default)]
    pub known_conflicts: Vec<String>,
    #[serde(default)]
    pub experts: Option<String>,
    #[serde(default)]
    pub concept_group: Option<String>,
    #[serde(default)]
    pub behavior_profile: Value,
    #[serde(default)]
    pub example_assets: Vec<String>,
    #[serde(default)]
    pub license: Value,
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub file_sha256: Option<String>,
    #[serde(default)]
    pub file_size: Option<u64>,
    /// `local` (in the local library) or `catalog` (metadata only).
    pub availability: String,
    /// `profiled`, `screened`, `quarantined`, `excluded` or `retired`.
    pub status: String,
    #[serde(default)]
    pub source: Value,
}

impl RegistryEntry {
    pub fn usable(&self) -> bool {
        self.status != "excluded" && self.status != "retired"
    }

    pub fn license_class(&self) -> &str {
        self.license.get("class").and_then(Value::as_str).unwrap_or("unknown")
    }

    /// Compact view used inside Cinema-9B task inputs.
    pub fn candidate_view(&self) -> Value {
        let mut v = json!({
            "id": self.id,
            "type": self.kind,
            "name": self.display_name,
            "base_family": self.base_family,
            "lineage": self.lineage,
            "availability": self.availability,
            "license_class": self.license_class(),
        });
        let m = v.as_object_mut().unwrap();
        if let Some(var) = &self.variant { m.insert("variant".into(), json!(var)); }
        if !self.compatible_tasks.is_empty() { m.insert("compatible_tasks".into(), json!(self.compatible_tasks)); }
        if !self.function_classes.is_empty() { m.insert("function_classes".into(), json!(self.function_classes)); }
        if !self.capabilities.is_empty() { m.insert("capabilities".into(), json!(self.capabilities)); }
        if let Some(w) = &self.weight_range { m.insert("weight_range".into(), json!(w)); }
        if !self.trigger_words.is_empty() { m.insert("trigger_words".into(), json!(self.trigger_words)); }
        if !self.known_conflicts.is_empty() { m.insert("known_conflicts".into(), json!(self.known_conflicts)); }
        if let Some(e) = &self.experts { m.insert("experts".into(), json!(e)); }
        v
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Registry {
    pub version: String,
    pub families: Vec<FamilyDescriptor>,
    pub entries: Vec<RegistryEntry>,
    #[serde(skip)]
    index: HashMap<String, usize>,
    #[serde(skip)]
    fam_index: HashMap<String, usize>,
}

impl Registry {
    pub fn new(version: String, families: Vec<FamilyDescriptor>, entries: Vec<RegistryEntry>) -> Self {
        let mut r = Registry { version, families, entries, index: HashMap::new(), fam_index: HashMap::new() };
        r.reindex();
        r
    }

    pub fn reindex(&mut self) {
        self.index = self.entries.iter().enumerate().map(|(i, e)| (e.id.clone(), i)).collect();
        self.fam_index = self.families.iter().enumerate().map(|(i, f)| (f.family.clone(), i)).collect();
    }

    pub fn get(&self, id: &str) -> Option<&RegistryEntry> {
        self.index.get(id).map(|&i| &self.entries[i])
    }

    pub fn family(&self, id: &str) -> Option<&FamilyDescriptor> {
        self.fam_index.get(id).map(|&i| &self.families[i])
    }

    /// A LoRA can be stacked on a model when the model family accepts the LoRA lineage.
    pub fn lora_fits(&self, lora: &RegistryEntry, model: &RegistryEntry) -> bool {
        match self.family(&model.base_family) {
            Some(f) => f.accepts_lineage(&lora.lineage),
            None => lora.lineage == model.lineage,
        }
    }

    pub fn usable(&self) -> impl Iterator<Item = &RegistryEntry> {
        self.entries.iter().filter(|e| e.usable())
    }
}
