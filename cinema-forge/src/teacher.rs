//! Teacher model client (OpenAI-compatible chat completions).

use crate::config::TeacherCfg;
use anyhow::{anyhow, Result};
use serde_json::{json, Value};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::Semaphore;

#[derive(Default)]
pub struct Usage {
    pub calls: AtomicU64,
    pub failures: AtomicU64,
    pub prompt_tokens: AtomicU64,
    pub completion_tokens: AtomicU64,
    pub reasoning_tokens: AtomicU64,
}

impl Usage {
    pub fn snapshot(&self) -> Value {
        json!({
            "calls": self.calls.load(Ordering::Relaxed),
            "failures": self.failures.load(Ordering::Relaxed),
            "prompt_tokens": self.prompt_tokens.load(Ordering::Relaxed),
            "completion_tokens": self.completion_tokens.load(Ordering::Relaxed),
            "reasoning_tokens": self.reasoning_tokens.load(Ordering::Relaxed),
        })
    }
}

#[derive(Clone)]
pub struct Teacher {
    client: reqwest::Client,
    cfg: TeacherCfg,
    token: String,
    sem: Arc<Semaphore>,
    pub usage: Arc<Usage>,
}

impl Teacher {
    pub fn new(cfg: TeacherCfg, token: String) -> Result<Self> {
        let client = reqwest::Client::builder().timeout(Duration::from_secs(cfg.timeout_sec)).build()?;
        let sem = Arc::new(Semaphore::new(cfg.concurrency.max(1)));
        Ok(Teacher { client, cfg, token, sem, usage: Arc::new(Usage::default()) })
    }

    pub fn model(&self) -> &str {
        &self.cfg.model
    }

    /// One chat completion returning the message content. Retries transient failures.
    pub async fn chat(&self, system: &str, user: &str, effort: &str, max_tokens: u32) -> Result<String> {
        self.chat_content(system, json!(user), effort, max_tokens).await
    }

    /// Like [`Teacher::chat`], with the user content given as a string or as an array of
    /// OpenAI content parts (text and `image_url` parts).
    pub async fn chat_content(&self, system: &str, user: Value, effort: &str, max_tokens: u32) -> Result<String> {
        // JSON output mode requires the word "JSON" in an input message; some gateways do not
        // count the system message, so the user content always states it.
        const NOTE: &str = "\n\n输出格式：一个 JSON 对象。";
        let user = match user {
            Value::String(s) if !s.contains("JSON") => Value::String(s + NOTE),
            Value::Array(mut parts) if !parts.iter().any(|p| p["text"].as_str().is_some_and(|t| t.contains("JSON"))) => {
                parts.push(json!({"type": "text", "text": NOTE.trim()}));
                Value::Array(parts)
            }
            other => other,
        };
        let _permit = self.sem.acquire().await?;
        let body = json!({
            "model": self.cfg.model,
            "messages": [{"role": "system", "content": system}, {"role": "user", "content": user}],
            "max_completion_tokens": max_tokens,
            "reasoning_effort": effort,
            "response_format": {"type": "json_object"},
        });
        let url = format!("{}/chat/completions", self.cfg.base_url.trim_end_matches('/'));
        let mut last = anyhow!("no attempt");
        for attempt in 0..6u32 {
            if attempt > 0 {
                tokio::time::sleep(Duration::from_secs(5 * 2u64.pow(attempt.min(5)))).await;
            }
            self.usage.calls.fetch_add(1, Ordering::Relaxed);
            let resp = self.client.post(&url).bearer_auth(&self.token).json(&body).send().await;
            let resp = match resp {
                Ok(r) => r,
                Err(e) => {
                    self.usage.failures.fetch_add(1, Ordering::Relaxed);
                    last = anyhow!("request: {e}");
                    continue;
                }
            };
            let status = resp.status();
            let text = resp.text().await.unwrap_or_default();
            if !status.is_success() {
                self.usage.failures.fetch_add(1, Ordering::Relaxed);
                last = anyhow!("HTTP {status}: {}", text.chars().take(300).collect::<String>());
                if status.as_u16() == 400 || status.as_u16() == 401 || status.as_u16() == 403 {
                    break;
                }
                continue;
            }
            let v: Value = match serde_json::from_str(&text) {
                Ok(v) => v,
                Err(e) => {
                    self.usage.failures.fetch_add(1, Ordering::Relaxed);
                    last = anyhow!("decode: {e}");
                    continue;
                }
            };
            if let Some(u) = v.get("usage") {
                let g = |p: &str| u.pointer(p).and_then(Value::as_u64).unwrap_or(0);
                self.usage.prompt_tokens.fetch_add(g("/prompt_tokens"), Ordering::Relaxed);
                self.usage.completion_tokens.fetch_add(g("/completion_tokens"), Ordering::Relaxed);
                self.usage.reasoning_tokens.fetch_add(g("/completion_tokens_details/reasoning_tokens"), Ordering::Relaxed);
            }
            let content = v.pointer("/choices/0/message/content").and_then(Value::as_str).unwrap_or("").to_string();
            if content.trim().is_empty() {
                self.usage.failures.fetch_add(1, Ordering::Relaxed);
                last = anyhow!("empty content (finish_reason {:?})", v.pointer("/choices/0/finish_reason"));
                continue;
            }
            return Ok(content);
        }
        Err(last)
    }

    pub async fn chat_json(&self, system: &str, user: &str, effort: &str, max_tokens: u32) -> Result<Value> {
        let c = self.chat(system, user, effort, max_tokens).await?;
        parse_json(&c).ok_or_else(|| anyhow!("teacher output is not a JSON object"))
    }

    pub async fn chat_content_json(&self, system: &str, user: Value, effort: &str, max_tokens: u32) -> Result<Value> {
        let c = self.chat_content(system, user, effort, max_tokens).await?;
        parse_json(&c).ok_or_else(|| anyhow!("teacher output is not a JSON object"))
    }
}

/// Parse a JSON object from model text, tolerating code fences or stray text.
pub fn parse_json(s: &str) -> Option<Value> {
    if let Ok(v) = serde_json::from_str::<Value>(s.trim()) {
        if v.is_object() {
            return Some(v);
        }
    }
    let a = s.find('{')?;
    let b = s.rfind('}')?;
    if b <= a {
        return None;
    }
    serde_json::from_str::<Value>(&s[a..=b]).ok().filter(Value::is_object)
}
