//! GPU discovery and allocation on a shared host.
//!
//! Policy: only cards in `allowed`; a card is eligible only when it has at
//! least `min_free_gib` free and utilization below `max_util`; jobs receive a
//! memory cap that leaves `headroom_gib` for other tenants. Nothing running
//! on a card is ever stopped or displaced.

use crate::config::GpuPolicy;
use serde::Serialize;
use std::collections::HashSet;

#[derive(Debug, Clone, Serialize)]
pub struct Gpu {
    pub index: u32,
    pub name: String,
    pub mem_used_mib: f64,
    pub mem_total_mib: f64,
    pub util: u32,
    pub processes: u32,
    pub allowed: bool,
    pub reserved_by: Option<String>,
    pub eligible: bool,
}

pub async fn query(policy: &GpuPolicy, reserved: &[(u32, String)]) -> Vec<Gpu> {
    let out = tokio::process::Command::new("nvidia-smi")
        .args(["--query-gpu=index,name,memory.used,memory.total,utilization.gpu,uuid", "--format=csv,noheader,nounits"])
        .output()
        .await;
    let apps = tokio::process::Command::new("nvidia-smi")
        .args(["--query-compute-apps=gpu_uuid,pid", "--format=csv,noheader"])
        .output()
        .await
        .map(|o| String::from_utf8_lossy(&o.stdout).to_string())
        .unwrap_or_default();
    let Ok(out) = out else { return vec![] };
    let text = String::from_utf8_lossy(&out.stdout);
    let mut v = vec![];
    for line in text.lines() {
        let f: Vec<&str> = line.split(',').map(str::trim).collect();
        if f.len() < 6 {
            continue;
        }
        let index: u32 = f[0].parse().unwrap_or(999);
        let used: f64 = f[2].parse().unwrap_or(0.0);
        let total: f64 = f[3].parse().unwrap_or(0.0);
        let util: u32 = f[4].parse().unwrap_or(100);
        let procs = apps.lines().filter(|l| l.starts_with(f[5])).count() as u32;
        let allowed = policy.allowed.contains(&index);
        let reserved_by = reserved.iter().find(|(i, _)| *i == index).map(|(_, j)| j.clone());
        let free_gib = (total - used) / 1024.0;
        let eligible = allowed && reserved_by.is_none() && free_gib >= policy.min_free_gib && util <= policy.max_util;
        v.push(Gpu { index, name: f[1].to_string(), mem_used_mib: used, mem_total_mib: total, util, processes: procs, allowed, reserved_by, eligible });
    }
    v
}

/// Pick up to `want` eligible cards (at least `min`), preferring the emptiest.
pub fn pick(gpus: &[Gpu], want: usize, min: usize) -> Option<Vec<u32>> {
    let mut c: Vec<&Gpu> = gpus.iter().filter(|g| g.eligible).collect();
    c.sort_by(|a, b| a.mem_used_mib.partial_cmp(&b.mem_used_mib).unwrap());
    let sel: Vec<u32> = c.iter().take(want).map(|g| g.index).collect();
    if sel.len() >= min.max(1) {
        Some(sel)
    } else {
        None
    }
}

/// Memory cap in GiB per process: the smallest free memory among the chosen
/// cards minus the headroom reserved for other tenants.
pub fn mem_cap_gib(gpus: &[Gpu], sel: &[u32], policy: &GpuPolicy) -> f64 {
    let set: HashSet<u32> = sel.iter().copied().collect();
    gpus.iter()
        .filter(|g| set.contains(&g.index))
        .map(|g| (g.mem_total_mib - g.mem_used_mib) / 1024.0 - policy.headroom_gib)
        .fold(f64::MAX, f64::min)
        .max(8.0)
}
