use anyhow::{Context, Result};
use serde::Deserialize;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Deserialize)]
pub struct GpuPolicy {
    /// GPU indices this service may ever use (shared hosts: never the reserved cards).
    pub allowed: Vec<u32>,
    /// A card is eligible only with at least this much free memory.
    pub min_free_gib: f64,
    /// A card is eligible only below this utilization (percent).
    pub max_util: u32,
    /// Memory left untouched for other tenants on a shared card.
    pub headroom_gib: f64,
}

#[derive(Debug, Clone, Deserialize)]
pub struct TeacherCfg {
    pub base_url: String,
    pub model: String,
    pub concurrency: usize,
    pub timeout_sec: u64,
}

/// Model test server (see modeltest.rs). All fields are optional in forge.toml.
#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct TestCfg {
    /// The test server exits after this many minutes without requests.
    pub idle_minutes: u32,
    /// Memory cap of the test server in GiB.
    pub mem_gib: f64,
    /// A card is used for the test server only with at least this much free.
    pub min_free_gib: f64,
}

impl Default for TestCfg {
    fn default() -> Self {
        Self { idle_minutes: 20, mem_gib: 40.0, min_free_gib: 36.0 }
    }
}

/// An inference server with the OpenAI chat API for evaluations (see infer.rs). Without
/// `base_url`, evaluations generate on local cards.
#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct InferenceCfg {
    /// e.g. "http://127.0.0.1:8909/v1"; a key, if the server wants one, is INFERENCE_API_KEY in
    /// the secrets file.
    pub base_url: String,
    /// The name the server gives the base model.
    pub base_model: String,
    /// Requests at once.
    pub concurrency: usize,
    /// Ask for a JSON object (`response_format`). Off: comparable with earlier evaluations.
    pub json_object: bool,
    pub timeout_sec: u64,
}

impl Default for InferenceCfg {
    fn default() -> Self {
        Self { base_url: String::new(), base_model: "qwen3.5-9b".into(), concurrency: 32, json_object: false, timeout_sec: 3600 }
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct Config {
    pub listen: String,
    pub data_dir: PathBuf,
    pub secrets_file: PathBuf,
    pub repo_dir: PathBuf,
    pub python: PathBuf,
    pub base_model: PathBuf,
    /// Root of the local model library scanned for the registry (read-only).
    pub model_library: PathBuf,
    pub gpu: GpuPolicy,
    pub teacher: TeacherCfg,
    #[serde(default)]
    pub test: TestCfg,
    #[serde(default)]
    pub inference: InferenceCfg,
}

impl Config {
    pub fn load(path: &Path) -> Result<Self> {
        let s = std::fs::read_to_string(path).with_context(|| format!("read {}", path.display()))?;
        Ok(toml::from_str(&s)?)
    }

    pub fn secrets(&self) -> Result<HashMap<String, String>> {
        let s = std::fs::read_to_string(&self.secrets_file).with_context(|| format!("read {}", self.secrets_file.display()))?;
        Ok(s.lines()
            .filter(|l| !l.trim().is_empty() && !l.trim_start().starts_with('#'))
            .filter_map(|l| l.split_once('='))
            .map(|(k, v)| (k.trim().to_string(), v.trim().to_string()))
            .collect())
    }

    pub fn dir(&self, sub: &str) -> PathBuf {
        self.data_dir.join(sub)
    }
}
