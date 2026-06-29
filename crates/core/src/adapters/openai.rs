//! OpenAI 协议适配。
//!
//! 支持端点：
//! - POST /v1/chat/completions
//! - POST /v1/completions
//! - POST /v1/embeddings
//! - GET  /v1/models
//! - GET  /v1/models/:model

use crate::error::{AppError, AppResult};
use crate::ipc::{
    chunk_to_sse_bytes, InternalChatRequest, InternalMessage, ResponseFormat, Tool, ToolCall,
};
use crate::state::AppState;
use axum::{
    extract::{Path, State},
    response::{sse::Sse, IntoResponse},
    Json,
};
use futures::stream::Stream;
use serde::{Deserialize, Serialize};
use std::convert::Infallible;
use std::sync::Arc;

// ---------- chat/completions ----------

#[derive(Debug, Deserialize)]
pub struct ChatCompletionsRequest {
    pub model: String,
    pub messages: Vec<OpenAIMessage>,
    #[serde(default)]
    pub temperature: Option<f32>,
    #[serde(default)]
    pub top_p: Option<f32>,
    #[serde(default)]
    pub max_tokens: Option<u32>,
    #[serde(default)]
    pub stop: Option<StopTokens>,
    #[serde(default)]
    pub stream: bool,
    #[serde(default)]
    pub seed: Option<i64>,
    #[serde(default)]
    pub user: Option<String>,
    /// OpenAI 工具列表（function calling）。
    #[serde(default)]
    pub tools: Vec<OpenAITool>,
    /// "auto" | "none" | {"type":"function","function":{"name":...}}
    #[serde(default)]
    pub tool_choice: Option<serde_json::Value>,
    /// 响应格式约束。
    #[serde(default)]
    pub response_format: Option<OpenAIResponseFormat>,
}

#[derive(Debug, Deserialize)]
pub struct OpenAITool {
    #[serde(rename = "type")]
    pub kind: String,
    pub function: OpenAIToolFunction,
}

#[derive(Debug, Deserialize)]
pub struct OpenAIToolFunction {
    pub name: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub parameters: Option<serde_json::Value>,
}

#[derive(Debug, Deserialize)]
pub struct OpenAIResponseFormat {
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(default)]
    pub json_schema: Option<serde_json::Value>,
}

#[derive(Debug, Deserialize, Serialize, Clone)]
pub struct OpenAIMessage {
    pub role: String,
    #[serde(default)]
    pub content: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// 工具调用（assistant 消息）。
    #[serde(default, skip_serializing_if = "Option::is_empty")]
    pub tool_calls: Vec<OpenAIToolCall>,
    /// 工具消息对应的 id。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_call_id: Option<String>,
}

#[derive(Debug, Deserialize, Serialize, Clone)]
pub struct OpenAIToolCall {
    pub id: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub function: OpenAIToolCallFunction,
}

#[derive(Debug, Deserialize, Serialize, Clone)]
pub struct OpenAIToolCallFunction {
    pub name: String,
    pub arguments: String,
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
pub enum StopTokens {
    Single(String),
    Many(Vec<String>),
}

impl StopTokens {
    fn into_vec(self) -> Vec<String> {
        match self {
            StopTokens::Single(s) => vec![s],
            StopTokens::Many(v) => v,
        }
    }
}

#[derive(Debug, Serialize)]
pub struct ChatCompletionsResponse {
    pub id: String,
    pub object: &'static str,
    pub created: i64,
    pub model: String,
    pub choices: Vec<ChatChoice>,
    pub usage: Usage,
}

#[derive(Debug, Serialize)]
pub struct ChatChoice {
    pub index: u32,
    pub message: ChatChoiceMessage,
    pub finish_reason: String,
}

#[derive(Debug, Serialize)]
pub struct ChatChoiceMessage {
    pub role: &'static str,
    /// 当存在工具调用时为 null
    #[serde(skip_serializing_if = "Option::is_none")]
    pub content: Option<String>,
    /// 工具调用列表
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool_calls: Option<Vec<OpenAIToolCall>>,
}

#[derive(Debug, Serialize)]
pub struct Usage {
    pub prompt_tokens: u32,
    pub completion_tokens: u32,
    pub total_tokens: u32,
}

pub async fn chat_completions(
    State(state): State<Arc<AppState>>,
    Json(req): Json<ChatCompletionsRequest>,
) -> AppResult<axum::response::Response> {
    let internal = InternalChatRequest {
        model: req.model.clone(),
        messages: req
            .messages
            .iter()
            .map(|m| InternalMessage {
                role: m.role.clone(),
                content: m.content.clone().unwrap_or_default(),
                tool_calls: m
                    .tool_calls
                    .iter()
                    .map(|tc| ToolCall {
                        id: tc.id.clone(),
                        kind: tc.kind.clone(),
                        function: crate::ipc::ToolCallFunction {
                            name: tc.function.name.clone(),
                            arguments: tc.function.arguments.clone(),
                        },
                    })
                    .collect(),
                tool_call_id: m.tool_call_id.clone(),
            })
            .collect(),
        temperature: req.temperature,
        top_p: req.top_p,
        top_k: None,
        max_tokens: req.max_tokens,
        stop: req.stop.map(|s| s.into_vec()).unwrap_or_default(),
        stream: req.stream,
        seed: req.seed,
        tools: req
            .tools
            .into_iter()
            .map(|t| Tool {
                kind: t.kind,
                function: crate::ipc::ToolFunction {
                    name: t.function.name,
                    description: t.function.description,
                    parameters: t
                        .function
                        .parameters
                        .unwrap_or(serde_json::json!({"type": "object", "properties": {}})),
                },
            })
            .collect(),
        tool_choice: req.tool_choice,
        response_format: req.response_format.map(|r| ResponseFormat {
            kind: r.kind,
            json_schema: r.json_schema,
        }),
    };

    if req.stream {
        let stream = state.sidecar.chat_stream(internal).await?;
        let sse = build_sse_stream(stream);
        Ok(Sse::new(sse).into_response())
    } else {
        let resp = state.sidecar.chat(internal).await?;
        let (content, tool_calls) = if resp.tool_calls.is_empty() {
            (Some(resp.content), None)
        } else {
            (None, Some(resp.tool_calls.into_iter().map(|tc| OpenAIToolCall {
                id: tc.id,
                kind: tc.kind,
                function: OpenAIToolCallFunction {
                    name: tc.function.name,
                    arguments: tc.function.arguments,
                },
            }).collect::<Vec<_>>()))
        };
        let out = ChatCompletionsResponse {
            id: resp.id,
            object: "chat.completion",
            created: chrono::Utc::now().timestamp(),
            model: resp.model,
            choices: vec![ChatChoice {
                index: 0,
                message: ChatChoiceMessage {
                    role: "assistant",
                    content,
                    tool_calls,
                },
                finish_reason: resp.finish_reason,
            }],
            usage: Usage {
                prompt_tokens: resp.prompt_tokens,
                completion_tokens: resp.completion_tokens,
                total_tokens: resp.prompt_tokens + resp.completion_tokens,
            },
        };
        Ok(Json(out).into_response())
    }
}

fn build_sse_stream(
    inner: crate::ipc::ChunkStream,
) -> impl Stream<Item = Result<axum::response::sse::Event, Infallible>> {
    use axum::response::sse::Event;
    async_stream::stream! {
        tokio::pin!(inner);
        while let Some(item) = futures::StreamExt::next(&mut inner).await {
            match item {
                Ok(chunk) => {
                    let bytes = chunk_to_sse_bytes(&chunk);
                    // 解析 bytes -> JSON 字符串作为 SSE data
                    let s = String::from_utf8_lossy(&bytes);
                    if let Some(data) = s.strip_prefix("data: ") {
                        let data = data.trim_end().to_string();
                        if data == "[DONE]" {
                            yield Ok(Event::default().data("[DONE]"));
                        } else {
                            yield Ok(Event::default().data(data));
                        }
                    }
                }
                Err(e) => {
                    let payload = serde_json::json!({
                        "error": { "code": e.to_string() }
                    });
                    yield Ok(Event::default().data(payload.to_string()));
                }
            }
        }
    }
}

// ---------- completions（legacy） ----------

#[derive(Debug, Deserialize)]
pub struct CompletionsRequest {
    pub model: String,
    pub prompt: String,
    #[serde(default)]
    pub max_tokens: Option<u32>,
    #[serde(default)]
    pub temperature: Option<f32>,
    #[serde(default)]
    pub stream: bool,
}

pub async fn completions(
    State(state): State<Arc<AppState>>,
    Json(req): Json<CompletionsRequest>,
) -> AppResult<axum::response::Response> {
    // 把单 prompt 包装为单条 user 消息
    let internal = InternalChatRequest {
        model: req.model.clone(),
        messages: vec![InternalMessage {
            role: "user".into(),
            content: req.prompt,
            tool_calls: vec![],
            tool_call_id: None,
        }],
        temperature: req.temperature,
        top_p: None,
        top_k: None,
        max_tokens: req.max_tokens,
        stop: vec![],
        stream: req.stream,
        seed: None,
        ..Default::default()
    };

    if req.stream {
        let stream = state.sidecar.chat_stream(internal).await?;
        let sse = build_sse_legacy_stream(stream, req.model);
        Ok(Sse::new(sse).into_response())
    } else {
        let resp = state.sidecar.chat(internal).await?;
        let out = serde_json::json!({
            "id": resp.id,
            "object": "text_completion",
            "created": chrono::Utc::now().timestamp(),
            "model": resp.model,
            "choices": [{
                "text": resp.content,
                "index": 0,
                "finish_reason": resp.finish_reason,
            }],
            "usage": {
                "prompt_tokens": resp.prompt_tokens,
                "completion_tokens": resp.completion_tokens,
                "total_tokens": resp.prompt_tokens + resp.completion_tokens,
            }
        });
        Ok(Json(out).into_response())
    }
}

fn build_sse_legacy_stream(
    inner: crate::ipc::ChunkStream,
    model: String,
) -> impl Stream<Item = Result<axum::response::sse::Event, Infallible>> {
    use axum::response::sse::Event;
    async_stream::stream! {
        tokio::pin!(inner);
        let id = format!("cmpl-{}", uuid::Uuid::new_v4());
        while let Some(item) = futures::StreamExt::next(&mut inner).await {
            if let Ok(chunk) = item {
                let payload = serde_json::json!({
                    "id": id,
                    "object": "text_completion",
                    "created": chrono::Utc::now().timestamp(),
                    "model": model,
                    "choices": [{
                        "text": chunk.delta,
                        "index": 0,
                        "finish_reason": chunk.finish_reason,
                    }],
                });
                yield Ok(Event::default().data(payload.to_string()));
                if chunk.finish_reason.is_some() {
                    yield Ok(Event::default().data("[DONE]"));
                }
            }
        }
    }
}

// ---------- embeddings ----------

#[derive(Debug, Deserialize)]
pub struct EmbeddingsRequest {
    pub model: String,
    pub input: serde_json::Value, // string | array
    #[serde(default)]
    pub encoding_format: Option<String>,
}

pub async fn embeddings(
    State(state): State<Arc<AppState>>,
    Json(req): Json<EmbeddingsRequest>,
) -> AppResult<axum::response::Response> {
    // 通过 sidecar 调用 embeddings
    let url = format!("{}/internal/embeddings", state.config.sidecar_url());
    let body = serde_json::json!({
        "model": req.model,
        "input": req.input,
    });
    let resp = state
        .sidecar
        // 复用内部 HTTP 客户端
        .http_post_json(&url, &body)
        .await?;
    Ok(Json(resp).into_response())
}

// ---------- models ----------

pub async fn list_models(
    State(state): State<Arc<AppState>>,
) -> AppResult<axum::response::Response> {
    let url = format!("{}/internal/models", state.config.sidecar_url());
    let body = state.sidecar.http_post_json(&url, &serde_json::json!({})).await?;
    Ok(Json(body).into_response())
}

pub async fn retrieve_model(
    State(state): State<Arc<AppState>>,
    Path(model): Path<String>,
) -> AppResult<axum::response::Response> {
    let url = format!("{}/internal/models/{}", state.config.sidecar_url(), model);
    let body = state
        .sidecar
        .http_post_json(&url, &serde_json::json!({}))
        .await
        .map_err(|e| match e {
            AppError::Upstream(msg) if msg.contains("404") => {
                AppError::NotFound(format!("model not found: {model}"))
            }
            other => other,
        })?;
    Ok(Json(body).into_response())
}
