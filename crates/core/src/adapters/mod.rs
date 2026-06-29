//! 协议适配层：把外部 API 形态转换为内部统一 IR，再交给 sidecar。

pub mod agent;
pub mod anthropic;
pub mod gemini;
pub mod ollama;
pub mod openai;
pub mod setup;
