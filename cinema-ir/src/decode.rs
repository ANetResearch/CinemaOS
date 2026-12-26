//! How Cinema-9B is asked: the output cap of each task and the one retry of an answer that reached it.
//!
//! Answers are greedy and carry no repetition penalty. An answer the server ended at the cap
//! (finish reason `length`) is asked for once more with [`RETRY_REPETITION_PENALTY`]: in the V0.2
//! evaluation this recovered 9 of the 11 outputs that looped until the cap, whereas the penalty on
//! every request made the model avoid identifiers it had already defined (docs/topics/v02-record.rst).

/// Repetition penalty of the single retry after an answer reached its cap.
pub const RETRY_REPETITION_PENALTY: f64 = 1.05;

/// Cap for a task not listed in [`max_tokens`].
pub const DEFAULT_MAX_TOKENS: u32 = 12288;

/// Output cap of a task (C01 … C12): about one and a half times the longest V0.2 training
/// demonstration of the task, in tokens of the Qwen3.5 tokenizer, rounded up to a multiple of
/// 1,024 and at least 2,048. C12 stays at 16,384 so that prompt and answer fit a 40,960-token context.
pub fn max_tokens(task: &str) -> u32 {
    match task {
        "C01" => 10240,
        "C02" => 6144,
        "C03" => 11264,
        "C04" => 2048,
        "C05" => 6144,
        "C06" => 4096,
        "C07" => 11264,
        "C08" => 7168,
        "C09" => 9216,
        "C10" => 3072,
        "C11" => 2048,
        "C12" => 16384,
        _ => DEFAULT_MAX_TOKENS,
    }
}

/// The task of a sample or prompt id such as `C01_h3-00009:brief` or `C12-00104:default`.
pub fn task_of(id: &str) -> &str {
    id.get(..3).filter(|t| t.starts_with('C') && t[1..].bytes().all(|b| b.is_ascii_digit())).unwrap_or("")
}

/// Whether an OpenAI chat answer ended at its cap.
pub fn reached_cap(answer: &serde_json::Value) -> bool {
    answer.pointer("/choices/0/finish_reason").and_then(serde_json::Value::as_str) == Some("length")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn caps_and_tasks() {
        assert_eq!(task_of("C01_h3-00009:brief"), "C01");
        assert_eq!(task_of("C12-00104:default"), "C12");
        assert_eq!(task_of("视频"), "");
        assert_eq!(task_of("Cx1"), "");
        assert_eq!(max_tokens(task_of("C02-00650:default")), 6144);
        assert_eq!(max_tokens("C99"), DEFAULT_MAX_TOKENS);
        assert!(reached_cap(&serde_json::json!({"choices": [{"finish_reason": "length"}]})));
        assert!(!reached_cap(&serde_json::json!({"choices": [{"finish_reason": "stop"}]})));
    }
}
