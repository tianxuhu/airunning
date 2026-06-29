//! Gemini 协议适配（v0.5 完整实现）。
//!
//! 端点：
//!   POST /v1beta/models/{model}:generateContent
//!   POST /v1beta/models/{model}:streamGenerateContent
//!
//! 关键字段：
//!   `contents[].parts`：`{text}` | `{functionCall}` | `{functionResponse}`
//!   `tools[].functionDeclarations[]`：工具声明
//!   `toolConfig.functionCallingConfig.mode`：`AUTO` | `ANY` | `NONE`
//!   `systemInstruction.parts`：单条文本
//!
//! ## 协议差异要点
//! - Gemini 的 role 只有 `user` / `model`（assistant → model）
//! - 工具结果（functionResponse）嵌在 `parts[]` 里、属于 user 角色消息
//! - 流式响应在 `streamGenerateContent` 路径上，每帧一个 `GenerateContentResponse`，
//!   `candidates[0].content.parts` 增量推送
//! - 工具调用在响应中是 `parts: [{functionCall: {name, args}}]`
//! - `finishReason`：`STOP` | `MAX_TOKENS` | `SAFETY` | `RECITATION` | `OTHER`

use crate::error::AppResult;
use crate::ipc::{
    InternalChatRequest, InternalChatResponse, InternalMessage, Tool as IRTool, ToolCall,
    ToolCallFunction, ToolFunction,
};
use crate::state::AppState;
use axum::{
    extract::{Path, State},
    response::{sse::Sse, IntoResponse},
    Json,
};
use futures::stream::Stream;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::convert::Infallible;
use std::sync::Arc;

// ============== 请求类型 ==============

#[derive(Debug, Deserialize)]
pub struct GenerateContentRequest {
    pub contents: Vec<GeminiContent>,
    #[serde(default)]
    pub system_instruction: Option<GeminiContent>,
    #[serde(default)]
    pub generation_config: Option<GeminiGenConfig>,
    #[serde(default)]
    pub tools: Vec<GeminiTool>,
    #[serde(default)]
    pub tool_config: Option<GeminiToolConfig>,
    #[serde(default)]
    pub safety_settings: Vec<Value>,
}

#[derive(Debug, Deserialize, Serialize, Clone, Default)]
pub struct GeminiContent {
    #[serde(default)]
    pub role: String,
    #[serde(default)]
    pub parts: Vec<GeminiPart>,
}

/// Gemini part 是一个 tagged union：`{text}` | `{functionCall}` | `{functionResponse}` | ...
/// 解析时我们尝试按字段名反序列化。Gemini API 使用 camelCase，我们 alias 到 snake_case。
#[derive(Debug, Deserialize, Serialize, Clone)]
#[serde(untagged)]
pub enum GeminiPart {
    Text { text: String },
    FunctionCall {
        #[serde(rename = "functionCall", alias = "functionCall")]
        function_call: GeminiFunctionCall,
        #[serde(
            default,
            skip_serializing_if = "Option::is_none",
            rename = "thoughtSignature",
            alias = "thoughtSignature"
        )]
        thought_signature: Option<String>,
    },
    FunctionResponse {
        #[serde(rename = "functionResponse", alias = "functionResponse")]
        function_response: GeminiFunctionResponse,
    },
    InlineData {
        #[serde(rename = "inlineData", alias = "inlineData")]
        inline_data: GeminiInlineData,
    },
    // 未知字段 fallback
    Other(Value),
}

#[derive(Debug, Deserialize, Serialize, Clone)]
pub struct GeminiFunctionCall {
    pub name: String,
    #[serde(default)]
    pub args: Value,
}

#[derive(Debug, Deserialize, Serialize, Clone)]
pub struct GeminiFunctionResponse {
    pub name: String,
    pub response: Value,
}

#[derive(Debug, Deserialize, Serialize, Clone)]
pub struct GeminiInlineData {
    #[serde(alias = "mimeType")]
    pub mime_type: String,
    pub data: String,
}

#[derive(Debug, Deserialize, Serialize, Clone, Default)]
pub struct GeminiGenConfig {
    #[serde(default)]
    pub temperature: Option<f32>,
    #[serde(default)]
    pub top_p: Option<f32>,
    #[serde(default)]
    pub top_k: Option<u32>,
    #[serde(default)]
    pub max_output_tokens: Option<u32>,
    #[serde(default)]
    pub stop_sequences: Vec<String>,
    #[serde(default)]
    pub candidate_count: Option<u32>,
    #[serde(default)]
    pub response_mime_type: Option<String>,
}

#[derive(Debug, Deserialize, Serialize, Clone)]
pub struct GeminiTool {
    #[serde(default)]
    pub function_declarations: Vec<GeminiFunctionDeclaration>,
}

#[derive(Debug, Deserialize, Serialize, Clone)]
pub struct GeminiFunctionDeclaration {
    pub name: String,
    #[serde(default)]
    pub description: Option<String>,
    /// JSON Schema 形式参数定义
    #[serde(default)]
    pub parameters: Value,
}

#[derive(Debug, Deserialize, Serialize, Clone)]
pub struct GeminiToolConfig {
    #[serde(default)]
    pub function_calling_config: Option<GeminiFunctionCallingConfig>,
}

#[derive(Debug, Deserialize, Serialize, Clone)]
pub struct GeminiFunctionCallingConfig {
    #[serde(default)]
    pub mode: Option<String>, // "AUTO" | "ANY" | "NONE"
    #[serde(default)]
    pub allowed_function_names: Vec<String>,
}

// ============== 响应类型 ==============

#[derive(Debug, Serialize)]
pub struct GenerateContentResponse {
    pub candidates: Vec<GeminiCandidate>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model_version: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub usage_metadata: Option<GeminiUsageMetadata>,
}

#[derive(Debug, Serialize)]
pub struct GeminiCandidate {
    pub content: GeminiContent,
    #[serde(rename = "finishReason", skip_serializing_if = "Option::is_none")]
    pub finish_reason: Option<String>,
    #[serde(rename = "finishMessage", skip_serializing_if = "Option::is_none")]
    pub finish_message: Option<String>,
    #[serde(default, skip_serializing_if = "u32_is_zero")]
    pub index: u32,
}

fn u32_is_zero(v: &u32) -> bool {
    *v == 0
}

#[derive(Debug, Serialize)]
pub struct GeminiUsageMetadata {
    #[serde(rename = "promptTokenCount")]
    pub prompt_token_count: u32,
    #[serde(rename = "candidatesTokenCount")]
    pub candidates_token_count: u32,
    #[serde(rename = "totalTokenCount")]
    pub total_token_count: u32,
}

// ============== 请求处理 ==============

pub async fn generate_content(
    State(state): State<Arc<AppState>>,
    Path((model, action)): Path<(String, String)>,
    Json(req): Json<GenerateContentRequest>,
) -> AppResult<axum::response::Response> {
    let is_stream = action == "streamGenerateContent";
    let internal = build_internal(&model, &req);

    if is_stream {
        let stream = state.sidecar.chat_stream(internal).await?;
        let sse = build_gemini_sse_stream(stream);
        Ok(Sse::new(sse).into_response())
    } else {
        let resp = state.sidecar.chat(internal).await?;
        Ok(Json(build_gemini_response(model, resp)).into_response())
    }
}

fn build_internal(model: &str, req: &GenerateContentRequest) -> InternalChatRequest {
    let mut msgs: Vec<InternalMessage> = Vec::new();

    if let Some(sys) = &req.system_instruction {
        let text = sys
            .parts
            .iter()
            .filter_map(|p| match p {
                GeminiPart::Text { text } => Some(text.as_str()),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join("");
        if !text.is_empty() {
            msgs.push(InternalMessage {
                role: "system".into(),
                content: text,
                tool_calls: vec![],
                tool_call_id: None,
            });
        }
    }

    for c in &req.contents {
        let role = match c.role.as_str() {
            "model" => "assistant",
            _ => "user",
        };
        for p in &c.parts {
            match p {
                GeminiPart::Text { text } => {
                    // 把 user/model 文本拼到一条消息里
                    if let Some(last) = msgs.last_mut() {
                        if last.role == role
                            && last.tool_calls.is_empty()
                            && last.tool_call_id.is_none()
                        {
                            last.content.push_str(text);
                            continue;
                        }
                    }
                    msgs.push(InternalMessage {
                        role: role.into(),
                        content: text.clone(),
                        tool_calls: vec![],
                        tool_call_id: None,
                    });
                }
                GeminiPart::FunctionCall { function_call, .. } => {
                    let args = serde_json::to_string(&function_call.args)
                        .unwrap_or_else(|_| "{}".into());
                    msgs.push(InternalMessage {
                        role: "assistant".into(),
                        content: String::new(),
                        tool_calls: vec![ToolCall {
                            id: format!(
                                "call_{}_{}",
                                uuid::Uuid::new_v4().simple(),
                                function_call.name
                            ),
                            kind: "function".into(),
                            function: ToolCallFunction {
                                name: function_call.name.clone(),
                                arguments: args,
                            },
                        }],
                        tool_call_id: None,
                    });
                }
                GeminiPart::FunctionResponse { function_response } => {
                    // tool 角色消息：content 用 response 序列化字符串
                    let c = match &function_response.response {
                        Value::String(s) => s.clone(),
                        other => other.to_string(),
                    };
                    msgs.push(InternalMessage {
                        role: "tool".into(),
                        content: c,
                        tool_calls: vec![],
                        tool_call_id: Some(format!(
                            "call_{}",
                            uuid::Uuid::new_v4().simple()
                        )),
                    });
                }
                _ => {
                    // 跳过：image 与未知
                }
            }
        }
    }

    // tools：把 Gemini 工具声明转 IR
    let tools: Vec<IRTool> = req
        .tools
        .iter()
        .flat_map(|t| t.function_declarations.iter())
        .map(|fd| IRTool {
            kind: "function".into(),
            function: ToolFunction {
                name: fd.name.clone(),
                description: fd.description.clone(),
                parameters: fd.parameters.clone(),
            },
        })
        .collect();

    // tool_config.mode -> tool_choice
    let tool_choice: Option<Value> = req
        .tool_config
        .as_ref()
        .and_then(|tc| tc.function_calling_config.as_ref())
        .and_then(|fc| fc.mode.as_ref())
        .map(|m| match m.as_str() {
            "ANY" => json!("required"),
            "NONE" => json!("none"),
            _ => json!("auto"),
        });

    let cfg = req.generation_config.clone().unwrap_or_default();
    let response_format = if let Some(mime) = &cfg.response_mime_type {
        if mime == "application/json" {
            Some(crate::ipc::ResponseFormat {
                kind: "json_object".into(),
                json_schema: None,
            })
        } else {
            None
        }
    } else {
        None
    };

    InternalChatRequest {
        model: model.to_string(),
        messages: msgs,
        temperature: cfg.temperature,
        top_p: cfg.top_p,
        top_k: cfg.top_k.map(|k| k as i32),
        max_tokens: cfg.max_output_tokens,
        stop: cfg.stop_sequences,
        stream: false,
        seed: None,
        tools,
        tool_choice,
        response_format,
    }
}

fn build_gemini_response(model: String, resp: InternalChatResponse) -> GenerateContentResponse {
    let mut parts: Vec<GeminiPart> = Vec::new();
    if !resp.content.is_empty() {
        parts.push(GeminiPart::Text { text: resp.content });
    }
    for tc in &resp.tool_calls {
        let args: Value =
            serde_json::from_str(&tc.function.arguments).unwrap_or(Value::Null);
        parts.push(GeminiPart::FunctionCall {
            function_call: GeminiFunctionCall {
                name: tc.function.name.clone(),
                args,
            },
            thought_signature: None,
        });
    }

    let finish_reason = if !resp.tool_calls.is_empty() {
        "STOP".to_string() // Gemini 没有专门的 tool_use finishReason
    } else {
        map_finish_reason(&resp.finish_reason).to_string()
    };

    GenerateContentResponse {
        candidates: vec![GeminiCandidate {
            content: GeminiContent {
                role: "model".into(),
                parts,
            },
            finish_reason: Some(finish_reason),
            finish_message: None,
            index: 0,
        }],
        model_version: Some(resp.model),
        usage_metadata: Some(GeminiUsageMetadata {
            prompt_token_count: resp.prompt_tokens,
            candidates_token_count: resp.completion_tokens,
            total_token_count: resp.prompt_tokens + resp.completion_tokens,
        }),
    }
}

fn map_finish_reason(s: &str) -> &'static str {
    match s {
        "stop" | "eos" => "STOP",
        "length" | "max_tokens" => "MAX_TOKENS",
        "safety" => "SAFETY",
        "recitation" => "RECITATION",
        _ => "OTHER",
    }
}

// ============== 流式响应 ==============

/// Gemini streamGenerateContent 输出与 generateContent 同构的 `GenerateContentResponse`，
/// 一次请求下发 N 个 `GenerateContentResponse`，最后一个通常带 `finishReason` 和 `usageMetadata`。
///
/// 客户端通常用 JSON 数组形式（加 `?alt=sse` 时为 SSE 帧）。这里我们用 `Event` 包裹 JSON 行。
fn build_gemini_sse_stream(
    inner: crate::ipc::ChunkStream,
) -> impl Stream<Item = Result<axum::response::sse::Event, Infallible>> {
    use axum::response::sse::Event;
    async_stream::stream! {
        tokio::pin!(inner);
        let mut prompt_tokens: u32 = 0;
        let mut completion_tokens: u32 = 0;
        let mut last_finish: Option<String> = None;
        let mut emitted_text: bool = false;
        let mut last_function_calls: Vec<ToolCall> = vec![];

        // 增量累积 tool_call_deltas 到完整 ToolCall
        let mut acc_tools: Vec<ToolCall> = vec![];

        while let Some(item) = futures::StreamExt::next(&mut inner).await {
            match item {
                Ok(chunk) => {
                    if chunk.prompt_tokens > prompt_tokens {
                        prompt_tokens = chunk.prompt_tokens;
                    }
                    if chunk.completion_tokens > completion_tokens {
                        completion_tokens = chunk.completion_tokens;
                    }

                    let mut parts: Vec<GeminiPart> = Vec::new();
                    if !chunk.delta.is_empty() {
                        parts.push(GeminiPart::Text { text: chunk.delta.clone() });
                        emitted_text = true;
                    }
                    for d in &chunk.tool_call_deltas {
                        let i = d.index;
                        while acc_tools.len() <= i {
                            acc_tools.push(ToolCall {
                                id: String::new(),
                                kind: "function".into(),
                                function: ToolCallFunction {
                                    name: String::new(),
                                    arguments: String::new(),
                                },
                            });
                        }
                        let entry = &mut acc_tools[i];
                        if let Some(id) = &d.id {
                            entry.id = id.clone();
                        }
                        if let Some(name) = &d.function_name {
                            entry.function.name = name.clone();
                        }
                        if let Some(args) = &d.arguments_delta {
                            entry.function.arguments.push_str(args);
                        }
                    }
                    // 把已经闭合（带 finish）的工具调用输出
                    if chunk.finish_reason.is_some() {
                        last_finish = Some(map_finish_reason(
                            chunk.finish_reason.as_deref().unwrap_or("stop"),
                        ).to_string());
                        last_function_calls = acc_tools.clone();
                    }
                    // 文本 + 工具增量合并为一帧
                    if !parts.is_empty() {
                        let resp = json!({
                            "candidates": [{
                                "content": {
                                    "role": "model",
                                    "parts": parts.iter().map(|p| match p {
                                        GeminiPart::Text { text } => json!({ "text": text }),
                                        _ => json!({}),
                                    }).collect::<Vec<_>>()
                                },
                                "index": 0,
                            }]
                        });
                        yield Ok(Event::default().data(resp.to_string()));
                    }

                    if let Some(fr) = &chunk.finish_reason {
                        // 收尾帧：发 tool_use parts（若有）+ finishReason + usageMetadata
                        let mut final_parts: Vec<Value> = Vec::new();
                        if !emitted_text && last_function_calls.is_empty() {
                            // 模型最终没输出文本（异常）：占位
                            final_parts.push(json!({ "text": "" }));
                        }
                        for tc in &last_function_calls {
                            let args: Value = serde_json::from_str(&tc.function.arguments)
                                .unwrap_or(Value::Null);
                            final_parts.push(json!({
                                "functionCall": { "name": tc.function.name, "args": args }
                            }));
                        }
                        let cand = json!({
                            "content": { "role": "model", "parts": final_parts },
                            "finishReason": map_finish_reason(fr),
                            "index": 0,
                        });
                        let resp = json!({
                            "candidates": [cand],
                            "modelVersion": inner_model_hint(&last_function_calls),
                            "usageMetadata": {
                                "promptTokenCount": prompt_tokens,
                                "candidatesTokenCount": completion_tokens,
                                "totalTokenCount": prompt_tokens + completion_tokens,
                            }
                        });
                        let _ = last_finish.take();
                        yield Ok(Event::default().data(resp.to_string()));
                    }
                }
                Err(e) => {
                    // 错误帧
                    let resp = json!({
                        "error": { "code": 500, "message": e.to_string(), "status": "INTERNAL" }
                    });
                    yield Ok(Event::default().event("error").data(resp.to_string()));
                    break;
                }
            }
        }
    }
}

fn inner_model_hint(_tools: &[ToolCall]) -> Option<String> {
    // 简化：流里不强制带 modelVersion（一般由客户端传入）；返回 None 让 JSON 跳过
    None
}
