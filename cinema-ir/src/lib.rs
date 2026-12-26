//! Cinema IR: protocol types, model family descriptors, the registry
//! protocol, prompt compilers and the Cinema Validator.
//!
//! See docs/topics/cinema-ir.rst and docs/topics/cinema-9b.rst.

pub mod compile;
pub mod decode;
pub mod family;
pub mod h3;
pub mod registry;
pub mod validate;

/// Version of the Cinema-9B task protocol used in training samples.
pub const PROTOCOL: &str = "cinema9b/v0.2";

/// System prompt shared by every Cinema-9B task.
pub const SYSTEM_PROMPT: &str = "你是 Cinema-9B，CinemaOS 的多模态制作规划模型，担任摄影指导、技术导演、分镜师、剪辑顾问与生成模型专家。\
你根据任务协议处理总导演的请求，只输出一个 JSON 对象，不输出任何解释、注释或代码块标记。\
只使用请求中给出的模型、LoRA、资产与参考；不编造模型名、文件名或数值来源；无法满足的约束在输出的相应字段中说明。";

/// Build the user message of a task sample.
pub fn user_message(task: &str, input: &serde_json::Value) -> String {
    format!(
        "【任务】{} {}\n【协议】{}\n【输入】\n{}",
        task,
        validate::task_name(task),
        PROTOCOL,
        serde_json::to_string(input).unwrap_or_default()
    )
}
