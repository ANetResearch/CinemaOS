use crate::config::Config;
use crate::teacher::Teacher;
use anyhow::Result;
use cinema_ir::registry::Registry;
use rusqlite::Connection;
use std::collections::HashMap;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex, RwLock};

pub struct Ctx {
    pub cfg: Config,
    pub db: Mutex<Connection>,
    pub registry: RwLock<Arc<Registry>>,
    pub teacher: Option<Teacher>,
    pub access_key: String,
    pub session_token: String,
    pub cancels: Mutex<HashMap<String, Arc<AtomicBool>>>,
}

impl Ctx {
    pub fn registry(&self) -> Arc<Registry> {
        self.registry.read().unwrap().clone()
    }

    pub fn set_registry(&self, r: Registry) {
        *self.registry.write().unwrap() = Arc::new(r);
    }

    pub fn with_db<T>(&self, f: impl FnOnce(&Connection) -> Result<T>) -> Option<T> {
        let c = self.db.lock().unwrap();
        match f(&c) {
            Ok(v) => Some(v),
            Err(e) => {
                tracing::error!("db: {e}");
                None
            }
        }
    }

    pub fn try_db<T>(&self, f: impl FnOnce(&Connection) -> Result<T>) -> Result<T> {
        let c = self.db.lock().unwrap();
        f(&c)
    }
}

/// Load the registry from `<data_dir>/registry.json`, or families only when absent.
pub fn load_registry(cfg: &Config) -> Result<Registry> {
    let p = cfg.data_dir.join("registry.json");
    if let Ok(s) = std::fs::read_to_string(&p) {
        let mut r: Registry = serde_json::from_str(&s)?;
        r.reindex();
        return Ok(r);
    }
    let fams = cinema_ir::family::load_families(&std::fs::read_to_string(cfg.repo_dir.join("cinema-registry/families.yaml"))?)?;
    Ok(Registry::new("families-only".into(), fams, vec![]))
}
