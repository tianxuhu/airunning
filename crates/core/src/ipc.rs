//! 与 Python 推理 sidecar 通信的 HTTP 客户端。
//!
//! v0.2 阶段所有内部 IR 仍以 JSON 形式经 HTTP 转发；v0.3+ 计划升级为 gRPC。

use crate::error::AppResult;
use bytes::Bytes;
use futures::Stream;
use reqwest::Client;
use serde::{Deserialize, Serialize};
use std::pin::Pin;

/// 工具定义（OpenAI 兼容）。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Tool {
    #[serde(rename = "type")]
    pub kind: String, // "function"
    pub function: ToolFunction,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolFunction {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// JSON Schema 描述的参数。
    pub parameters: serde_json::Value,
}

/// 响应格式约束。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResponseFormat {
    #[serde(rename = "type")]
    pub kind: String, // "text" | "json_object" | "json_schema"
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub json_schema: Option<serde_json::Value>,
}

/// 模型产出的工具调用。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolCall {
    pub id: String,
    #[serde(rename = "type")]
    pub kind: String, // "function"
    pub function: ToolCallFunction,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolCallFunction {
    pub name: String,
    /// JSON 字符串形式的参数。
    pub arguments: String,
}

/// 内部统一的推理请求（IR），由各协议适配器构造而来。
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct InternalChatRequest {
    pub model: String,
    pub messages: Vec<InternalMessage>,
    #[serde(default)]
    pub temperature: Option<f32>,
    #[serde(default)]
    pub top_p: Option<f32>,
    #[serde(default)]
    pub top_k: Option<i32>,
    #[serde(default)]
    pub max_tokens: Option<u32>,
    #[serde(default)]
    pub stop: Vec<String>,
    #[serde(default)]
    pub stream: bool,
    #[serde(default)]
    pub seed: Option<i64>,
    /// OpenAI 风格工具列表。
    #[serde(default)]
    pub tools: Vec<Tool>,
    /// "auto" | "none" | {"type":"function","function":{"name":...}}
    #[serde(default)]
    pub tool_choice: Option<serde_json::Value>,
    /// 响应格式约束。
    #[serde(default)]
    pub response_format: Option<ResponseFormat>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InternalMessage {
    pub role: String,
    pub content: String,
    /// 助手消息上的工具调用。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tool_calls: Vec<ToolCall>,
    /// 工具消息对应的 tool_call id。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_call_id: Option<String>,
}

/// 内部统一响应（非流式）。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InternalChatResponse {
    pub id: String,
    pub model: String,
    pub content: String,
    pub prompt_tokens: u32,
    pub completion_tokens: u32,
    pub finish_reason: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tool_calls: Vec<ToolCall>,
}

/// 流式 chunk。
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct InternalChatChunk {
    pub id: String,
    pub model: String,
    pub delta: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub finish_reason: Option<String>,
    /// 流式工具调用增量（按 index 顺序累积）。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tool_call_deltas: Vec<ToolCallDelta>,
    /// 仅在最后一个 chunk（finish_reason 非空）上非零。
    #[serde(default, skip_serializing_if = "is_zero_u32")]
    pub prompt_tokens: u32,
    #[serde(default, skip_serializing_if = "is_zero_u32")]
    pub completion_tokens: u32,
}

fn is_zero_u32(v: &u32) -> bool {
    *v == 0
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolCallDelta {
    pub index: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub function_name: Option<String>,
    /// 增量参数片段（拼接到 arguments）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub arguments_delta: Option<String>,
}

pub type ChunkStream =
    Pin<Box<dyn Stream<Item = AppResult<InternalChatChunk>> + Send + 'static>>;

#[derive(Clone)]
pub struct SidecarClient {
    base_url: String,
    http: Client,
}

impl SidecarClient {
    pub fn new(base_url: impl Into<String>) -> Self {
        let http = Client::builder()
            .timeout(std::time::Duration::from_secs(600))
            .build()
            .expect("build reqwest client");
        Self {
            base_url: base_url.into(),
            http,
        }
    }

    pub fn base_url(&self) -> &str {
        &self.base_url
    }

    /// 非流式对话。
    pub async fn chat(&self, req: InternalChatRequest) -> AppResult<InternalChatResponse> {
        let url = format!("{}/internal/chat", self.base_url);
        let resp = self
            .http
            .post(&url)
            .json(&req)
            .send()
            .await?
            .error_for_status()
            .map_err(|e| crate::error::AppError::Upstream(e.to_string()))?
            .json::<InternalChatResponse>()
            .await
            .map_err(|e| crate::error::AppError::Upstream(e.to_string()))?;
        Ok(resp)
    }

    /// 流式对话。
    pub async fn chat_stream(&self, req: InternalChatRequest) -> AppResult<ChunkStream> {
        let url = format!("{}/internal/chat/stream", self.base_url);
        let resp = self
            .http
            .post(&url)
            .json(&req)
            .send()
            .await?
            .error_for_status()
            .map_err(|e| crate::error::AppError::Upstream(e.to_string()))?;

        let byte_stream = resp.bytes_stream();
        let chunk_stream = eventsource_stream::EventStream::new(byte_stream)
            .map(|evt| match evt {
                Ok(evt) => {
                    let data = evt.data;
                    if data.trim() == "[DONE]" {
                        // 终止帧：交由调用方识别 finish_reason
                        Ok(InternalChatChunk {
                            id: String::new(),
                            model: String::new(),
                            delta: String::new(),
                            finish_reason: Some("stop".to_string()),
                        })
                    } else {
                        serde_json::from_str::<InternalChatChunk>(&data)
                            .map_err(|e| crate::error::AppError::Upstream(e.to_string()))
                    }
                }
                Err(e) => Err(crate::error::AppError::Upstream(e.to_string())),
            });

        Ok(Box::pin(chunk_stream))
    }

    /// 健康检查。
    pub async fn health(&self) -> AppResult<bool> {
        let url = format!("{}/healthz", self.base_url);
        let resp = self.http.get(&url).send().await?;
        Ok(resp.status().is_success())
    }

    /// 通用内部 JSON POST（供 adapters 调用 sidecar 的非 IR 接口）。
    pub async fn http_post_json(
        &self,
        url: &str,
        body: &serde_json::Value,
    ) -> AppResult<serde_json::Value> {
        let resp = self
            .http
            .post(url)
            .json(body)
            .send()
            .await?
            .error_for_status()
            .map_err(|e| crate::error::AppError::Upstream(e.to_string()))?
            .json::<serde_json::Value>()
            .await
            .map_err(|e| crate::error::AppError::Upstream(e.to_string()))?;
        Ok(resp)
    }
}

/// 把 IR chunk 序列化为 OpenAI 兼容的 SSE 字节流。
pub fn chunk_to_sse_bytes(
    chunk: &InternalChatChunk,
) -> Bytes {
    let tool_calls_json: Vec<serde_json::Value> = chunk
        .tool_call_deltas
        .iter()
        .map(|d| {
            let mut obj = serde_json::json!({ "index": d.index });
            if let Some(id) = &d.id {
                obj["id"] = serde_json::Value::String(id.clone());
            }
            obj["type"] = serde_json::Value::String("function".into());
            if let Some(name) = &d.function_name {
                obj["function"] = serde_json::json!({ "name": name, "arguments": "" });
            } else if let Some(args) = &d.arguments_delta {
                obj["function"] = serde_json::json!({ "arguments": args });
            }
            obj
        })
        .collect();

    let mut delta = serde_json::json!({});
    if !chunk.delta.is_empty() {
        delta["content"] = serde_json::Value::String(chunk.delta.clone());
    }
    if !tool_calls_json.is_empty() {
        delta["tool_calls"] = serde_json::Value::Array(tool_calls_json);
    }

    let payload = serde_json::json!({
        "id": chunk.id,
        "object": "chat.completion.chunk",
        "created": chrono::Utc::now().timestamp(),
        "model": chunk.model,
        "choices": [{
            "index": 0,
            "delta": delta,
            "finish_reason": chunk.finish_reason,
        }],
    });
    Bytes::from(format!("data: {}\n\n", payload))
}
