//! Inference Gateway (docs/topics/runtime.rst): the clients of the inference platform. Text goes to
//! an OpenAI chat server that holds Cinema-9B; pictures and video go to the media service.

use anyhow::{anyhow, bail, Context, Result};
use cinema_ir::registry::Registry;
use cinema_ir::validate::{validate, Report};
use cinema_ir::decode;
use serde_json::{json, Value};
use std::time::{Duration, Instant};

/// Cinema-9B behind an OpenAI chat server.
pub struct Text {
    client: reqwest::Client,
    url: String,
    model: String,
}

/// The answer without a closed thinking part, and the JSON object in it.
fn parse(text: &str) -> Option<Value> {
    let t = text.split_once("</think>").map_or(text, |(_, rest)| rest).trim();
    let whole = serde_json::from_str::<Value>(t).ok().filter(Value::is_object);
    whole.or_else(|| {
        let (a, b) = (t.find('{')?, t.rfind('}')?);
        serde_json::from_str::<Value>(t.get(a..=b)?).ok().filter(Value::is_object)
    })
}

impl Text {
    pub fn new(url: &str, model: &str) -> Result<Self> {
        let client = reqwest::Client::builder().connect_timeout(Duration::from_secs(10)).timeout(Duration::from_secs(3600)).build()?;
        Ok(Self { client, url: url.trim_end_matches('/').to_string(), model: model.to_string() })
    }

    /// One chat request. A server that is busy, restarting or has not yet loaded the model, and an
    /// answer it cut off, are asked again for about five minutes.
    async fn chat(&self, body: &Value) -> Result<Value> {
        let mut last = String::new();
        for attempt in 0..8u32 {
            if attempt > 0 {
                tokio::time::sleep(Duration::from_secs((5 * 2u64.pow(attempt)).min(60))).await;
            }
            let resp = match self.client.post(format!("{}/chat/completions", self.url)).json(body).send().await {
                Ok(r) => r,
                Err(e) => {
                    last = format!("request: {e}");
                    continue;
                }
            };
            let status = resp.status();
            let text = resp.text().await.unwrap_or_default();
            let why = format!("HTTP {status}: {}", text.chars().take(300).collect::<String>());
            if status.is_success() {
                let v: Value = serde_json::from_str(&text).context("chat answer")?;
                match v.pointer("/choices/0/finish_reason").and_then(Value::as_str) {
                    None | Some("stop" | "length") => return Ok(v),
                    Some(r) => last = format!("the answer was cut off ({r})"),
                }
            } else if status.is_server_error() || matches!(status.as_u16(), 404 | 429) {
                last = why;
            } else {
                bail!(why);
            }
        }
        bail!("the text service did not answer: {last}")
    }

    /// Asks Cinema-9B for one task with the production decoding of `cinema_ir::decode`: greedy, the
    /// task's output cap, and once more with the retry penalty when the answer reaches the cap. An
    /// answer that is no JSON object or fails the Cinema Validator is asked for once more with
    /// sampling; the answer with fewer validation errors is kept. The record holds the input, the
    /// output, the validator report and every attempt.
    pub async fn ask(&self, task: &str, input: &Value, reg: &Registry) -> Result<Value> {
        let start = Instant::now();
        let messages = json!([
            {"role": "system", "content": cinema_ir::SYSTEM_PROMPT},
            {"role": "user", "content": cinema_ir::user_message(task, input)},
        ]);
        let mut attempts = vec![];
        let mut best: Option<(usize, Value)> = None;
        for sampling in [false, true] {
            let mut body = json!({
                "model": self.model, "messages": messages, "max_tokens": decode::max_tokens(task), "temperature": 0,
                "chat_template_kwargs": {"enable_thinking": false},
            });
            if sampling {
                body["temperature"] = json!(0.7);
                body["top_p"] = json!(0.95);
                body["seed"] = json!(1);
            }
            let t = Instant::now();
            let mut v = self.chat(&body).await?;
            let mut first_tokens = Value::Null;
            if decode::reached_cap(&v) {
                first_tokens = v.pointer("/usage/completion_tokens").cloned().unwrap_or(Value::Null);
                body["repetition_penalty"] = json!(decode::RETRY_REPETITION_PENALTY);
                v = self.chat(&body).await?;
            }
            let text = v.pointer("/choices/0/message/content").and_then(Value::as_str).unwrap_or("").to_string();
            let output = parse(&text);
            let report = match &output {
                Some(o) => validate(task, input, o, reg),
                None => Report { ok: false, errors: vec!["the answer is not a JSON object".into()], warnings: vec![] },
            };
            attempts.push(json!({
                "sampling": sampling, "tokens": v.pointer("/usage/completion_tokens"), "finish": v.pointer("/choices/0/finish_reason"),
                "retried_at_cap": !first_tokens.is_null(), "first_tokens": first_tokens, "seconds": t.elapsed().as_secs_f64(),
                "errors": report.errors, "warnings": report.warnings,
            }));
            let errors = if output.is_some() { report.errors.len() } else { usize::MAX };
            if best.as_ref().map_or(true, |(e, _)| errors < *e) {
                best = Some((errors, json!({"output": output, "text": text, "report": report})));
            }
            if report.ok {
                break;
            }
        }
        let (errors, mut rec) = best.ok_or_else(|| anyhow!("no attempt"))?;
        if errors == usize::MAX {
            bail!("{task}: Cinema-9B gave no JSON object in {} attempts", attempts.len());
        }
        rec["task"] = json!(task);
        rec["model"] = json!(self.model);
        rec["input"] = input.clone();
        rec["attempts"] = json!(attempts);
        rec["seconds"] = json!(start.elapsed().as_secs_f64());
        Ok(rec)
    }
}

/// The media service: one POST starts a picture or video job, its state is polled, and the file is
/// fetched when the job is complete.
pub struct Media {
    client: reqwest::Client,
    url: String,
}

/// A state without long strings (prompts and inline files stay in our own records).
fn short(v: &Value) -> Value {
    match v {
        Value::String(s) if s.len() > 1000 => json!(format!("({} bytes)", s.len())),
        Value::Object(m) => Value::Object(m.iter().map(|(k, x)| (k.clone(), short(x))).collect()),
        Value::Array(a) => Value::Array(a.iter().map(short).collect()),
        x => x.clone(),
    }
}

impl Media {
    pub fn new(url: &str) -> Result<Self> {
        let client = reqwest::Client::builder().connect_timeout(Duration::from_secs(10)).timeout(Duration::from_secs(600)).build()?;
        Ok(Self { client, url: url.trim_end_matches('/').to_string() })
    }

    /// Runs one job and returns the file, the final state and the seconds from submission to file.
    pub async fn run(&self, body: &Value) -> Result<(Vec<u8>, Value, f64)> {
        let start = Instant::now();
        let resp = self.client.post(format!("{}/images", self.url)).json(body).send().await.context("media submit")?;
        let status = resp.status();
        let text = resp.text().await.unwrap_or_default();
        if !status.is_success() {
            bail!("media submit HTTP {status}: {}", text.chars().take(600).collect::<String>());
        }
        let job: Value = serde_json::from_str(&text).context("media submit answer")?;
        let id = job["id"].as_str().ok_or_else(|| anyhow!("media submit gave no id: {}", text.chars().take(300).collect::<String>()))?.to_string();
        let until = Instant::now() + Duration::from_secs(4 * 3600);
        let state = loop {
            tokio::time::sleep(Duration::from_secs(2)).await;
            if Instant::now() > until {
                bail!("media job {id} did not finish within four hours");
            }
            let Ok(r) = self.client.get(format!("{}/images/{id}", self.url)).send().await else { continue };
            if !r.status().is_success() {
                continue;
            }
            let Ok(s) = r.json::<Value>().await else { continue };
            if matches!(s["status"].as_str(), Some("completed" | "failed" | "cancelled")) {
                break s;
            }
        };
        if state["status"] != "completed" {
            bail!("media job {id} {}: {}", state["status"], state["error"]);
        }
        let file = self.client.get(format!("{}/images/{id}/content?index=0", self.url)).send().await?.error_for_status()?.bytes().await?.to_vec();
        Ok((file, json!({"id": id, "state": short(&state)}), start.elapsed().as_secs_f64()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn answers_are_read_without_thinking_and_fences() {
        assert_eq!(parse("<think>x</think>\n{\"a\":1}"), Some(json!({"a": 1})));
        assert_eq!(parse("```json\n{\"a\":1}\n```"), Some(json!({"a": 1})));
        assert_eq!(parse("[1]"), None);
        assert_eq!(short(&json!({"p": "x".repeat(2000), "n": 1}))["p"], json!("(2000 bytes)"));
    }
}
