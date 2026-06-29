//! Anthropic 协议适配（v0.5 完整实现）。
//!
//! 端点：POST /v1/messages（支持 `stream: true`）
//! 关键字段：`model`、`messages`、`max_tokens`、`system`、`stream`、`tools`、`tool_choice`。
//!
//! ## 协议差异要点
//! - `messages[].content` 既可以是字符串，也可以是 `ContentBlock[]`（含 text / tool_use / tool_result / image）
//! - 工具定义形如 `{name, description, input_schema}`（直接放在 tools[]，无 `type:"function"` 外层）
//! - `tool_choice`：`{"type":"auto"}` | `{"type":"any"}` | `{"type":"tool","name":"..."}`
//! - 响应 `content` 为 `ContentBlock[]`，含 `text` 与 `tool_use`
//! - 流式事件：`message_start` → `content_block_start` → `content_block_delta` → `content_block_stop` → `message_delta` → `message_stop` + 可选 `ping`
//! - `stop_reason`：`end_turn` | `max_tokens` | `stop_sequence` | `tool_use`

use crate::error::AppResult;
use crate::ipc::{
    InternalChatRequest, InternalChatResponse, InternalMessage,
    Tool as IRTool, ToolCall, ToolCallFunction, ToolFunction,
};
use crate::state::AppState;
use axum::{
    extract::State,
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
pub struct MessagesRequest {
    pub model: String,
    pub messages: Vec<AnthropicMessage>,
    pub max_tokens: u32,
    #[serde(default)]
    pub system: Option<AnthropicSystem>,
    #[serde(default)]
    pub temperature: Option<f32>,
    #[serde(default)]
    pub top_p: Option<f32>,
    #[serde(default)]
    pub top_k: Option<u32>,
    #[serde(default)]
    pub stop_sequences: Vec<String>,
    #[serde(default)]
    pub stream: bool,
    #[serde(default)]
    pub tools: Vec<AnthropicTool>,
    #[serde(default)]
    pub tool_choice: Option<AnthropicToolChoice>,
    #[serde(default)]
    pub metadata: Option<Value>,
}

/// system 字段支持字符串或 `[{"type":"text","text":"..."}]` 数组（多段）。
#[derive(Debug, Deserialize, Clone)]
#[serde(untagged)]
pub enum AnthropicSystem {
    Text(String),
    Blocks(Vec<AnthropicSystemBlock>),
}

#[derive(Debug, Deserialize, Clone)]
pub struct AnthropicSystemBlock {
    #[serde(rename = "type")]
    pub kind: String,
    pub text: String,
}

impl AnthropicSystem {
    pub fn as_text(&self) -> String {
        match self {
            AnthropicSystem::Text(s) => s.clone(),
            AnthropicSystem::Blocks(bs) => bs
                .iter()
                .filter(|b| b.kind == "text")
                .map(|b| b.text.as_str())
                .collect::<Vec<_>>()
                .join("\n"),
        }
    }
}

#[derive(Debug, Deserialize, Clone)]
pub struct AnthropicMessage {
    pub role: String,
    pub content: AnthropicMessageContent,
}

/// message.content 支持字符串或 block 数组。
#[derive(Debug, Deserialize, Clone)]
#[serde(untagged)]
pub enum AnthropicMessageContent {
    Text(String),
    Blocks(Vec<AnthropicContentBlock>),
}

impl AnthropicMessageContent {
    /// 抽取纯文本（如全为 text 块则 join）。
    pub fn text_only(&self) -> String {
        match self {
            AnthropicMessageContent::Text(s) => s.clone(),
            AnthropicMessageContent::Blocks(bs) => bs
                .iter()
                .filter_map(|b| match b {
                    AnthropicContentBlock::Text { text, .. } => Some(text.as_str()),
                    _ => None,
                })
                .collect::<Vec<_>>()
                .join(""),
        }
    }

    /// 把 block 数组拆分成多个 InternalMessage（一个 tool_use / tool_result 一条消息）。
    /// 文本块 + 其余块混合时，把 text 拼成单条 user/assistant 消息；tool_use/tool_result 单独成条。
    pub fn into_ir_messages(&self, role: &str) -> Vec<InternalMessage> {
        match self {
            AnthropicMessageContent::Text(s) => vec![InternalMessage {
                role: role.to_string(),
                content: s.clone(),
                tool_calls: vec![],
                tool_call_id: None,
            }],
            AnthropicMessageContent::Blocks(bs) => {
                let mut out = Vec::new();
                // 累积 text 块
                let mut text_acc = String::new();
                let mut has_text = false;
                for b in bs {
                    match b {
                        AnthropicContentBlock::Text { text, .. } => {
                            text_acc.push_str(text);
                            has_text = true;
                        }
                        AnthropicContentBlock::ToolUse { id, name, input } => {
                            if has_text {
                                out.push(InternalMessage {
                                    role: role.to_string(),
                                    content: std::mem::take(&mut text_acc),
                                    tool_calls: vec![],
                                    tool_call_id: None,
                                });
                                has_text = false;
                            }
                            out.push(InternalMessage {
                                role: "assistant".into(),
                                content: String::new(),
                                tool_calls: vec![ToolCall {
                                    id: id.clone(),
                                    kind: "function".into(),
                                    function: ToolCallFunction {
                                        name: name.clone(),
                                        arguments: serde_json::to_string(input)
                                            .unwrap_or_else(|_| "{}".into()),
                                    },
                                }],
                                tool_call_id: None,
                            });
                        }
                        AnthropicContentBlock::ToolResult {
                            tool_use_id,
                            content,
                            ..
                        } => {
                            if has_text {
                                out.push(InternalMessage {
                                    role: role.to_string(),
                                    content: std::mem::take(&mut text_acc),
                                    tool_calls: vec![],
                                    tool_call_id: None,
                                });
                                has_text = false;
                            }
                            let c = match content {
                                Some(ToolResultContent::Text(s)) => s.clone(),
                                Some(ToolResultContent::Blocks(blocks)) => blocks
                                    .iter()
                                    .filter_map(|b| match b {
                                        AnthropicContentBlock::Text { text, .. } => {
                                            Some(text.as_str())
                                        }
                                        _ => None,
                                    })
                                    .collect::<Vec<_>>()
                                    .join(""),
                                None => String::new(),
                            };
                            out.push(InternalMessage {
                                role: "tool".into(),
                                content: c,
                                tool_calls: vec![],
                                tool_call_id: Some(tool_use_id.clone()),
                            });
                        }
                        AnthropicContentBlock::Image { .. } => {
                            // 暂不支持 image：吞掉但记录
                            tracing::warn!("anthropic: image content block ignored (not yet supported)");
                        }
                    }
                }
                if has_text {
                    out.push(InternalMessage {
                        role: role.to_string(),
                        content: text_acc,
                        tool_calls: vec![],
                        tool_call_id: None,
                    });
                }
                out
            }
        }
    }
}

#[derive(Debug, Deserialize, Serialize, Clone)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum AnthropicContentBlock {
    Text { text: String },
    ToolUse {
        id: String,
        name: String,
        input: Value,
    },
    ToolResult {
        tool_use_id: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        content: Option<ToolResultContent>,
        #[serde(default, skip_serializing_if = "is_false")]
        is_error: bool,
    },
    Image {
        source: Value,
    },
}

fn is_false(b: &bool) -> bool {
    !*b
}

/// tool_result.content 可为字符串或 block 数组。
#[derive(Debug, Deserialize, Serialize, Clone)]
#[serde(untagged)]
pub enum ToolResultContent {
    Text(String),
    Blocks(Vec<AnthropicContentBlock>),
}

#[derive(Debug, Deserialize, Clone)]
pub struct AnthropicTool {
    pub name: String,
    #[serde(default)]
    pub description: Option<String>,
    pub input_schema: Value,
}

#[derive(Debug, Deserialize, Clone)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum AnthropicToolChoice {
    Auto,
    Any,
    Tool { name: String },
    None,
}

// ============== 响应类型 ==============

#[derive(Debug, Serialize)]
pub struct MessagesResponse {
    pub id: String,
    #[serde(rename = "type")]
    pub kind: &'static str,
    pub role: &'static str,
    pub content: Vec<AnthropicResponseBlock>,
    pub model: String,
    pub stop_reason: Option<String>,
    pub stop_sequence: Option<String>,
    pub usage: AnthropicUsage,
}

#[derive(Debug, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum AnthropicResponseBlock {
    Text { text: String },
    ToolUse {
        id: String,
        name: String,
        input: Value,
    },
}

#[derive(Debug, Serialize)]
pub struct AnthropicUsage {
    pub input_tokens: u32,
    pub output_tokens: u32,
}

// ============== 请求处理 ==============

pub async fn messages(
    State(state): State<Arc<AppState>>,
    Json(req): Json<MessagesRequest>,
) -> AppResult<axum::response::Response> {
    let (internal, tool_choice) = build_internal(&req);

    if req.stream {
        let stream = state.sidecar.chat_stream(internal).await?;
        let sse = build_anthropic_sse_stream(stream, req.model.clone(), tool_choice);
        Ok(Sse::new(sse).into_response())
    } else {
        let resp = state.sidecar.chat(internal).await?;
        Ok(Json(build_anthropic_response(&req.model, resp)).into_response())
    }
}

/// 把 Anthropic 请求转换为内部 IR（消息 + 工具）。
fn build_internal(req: &MessagesRequest) -> (InternalChatRequest, Option<AnthropicToolChoice>) {
    let mut msgs: Vec<InternalMessage> = Vec::new();
    if let Some(sys) = &req.system {
        let s = sys.as_text();
        if !s.is_empty() {
            msgs.push(InternalMessage {
                role: "system".into(),
                content: s,
                tool_calls: vec![],
                tool_call_id: None,
            });
        }
    }
    for m in &req.messages {
        msgs.extend(m.content.into_ir_messages(&m.role));
    }

    // tool_choice 转换：Anthropic -> IR
    let tool_choice_value: Option<Value> = req.tool_choice.as_ref().map(|c| match c {
        AnthropicToolChoice::Auto | AnthropicToolChoice::Any => json!("auto"),
        AnthropicToolChoice::Tool { name } => json!({ "type": "function", "function": { "name": name } }),
        AnthropicToolChoice::None => json!("none"),
    });

    let tools: Vec<IRTool> = req
        .tools
        .iter()
        .map(|t| IRTool {
            kind: "function".into(),
            function: ToolFunction {
                name: t.name.clone(),
                description: t.description.clone(),
                parameters: t.input_schema.clone(),
            },
        })
        .collect();

    let internal = InternalChatRequest {
        model: req.model.clone(),
        messages: msgs,
        temperature: req.temperature,
        top_p: req.top_p,
        top_k: req.top_k.map(|k| k as i32),
        max_tokens: Some(req.max_tokens),
        stop: req.stop_sequences.clone(),
        stream: false, // 流式走另一条路径
        seed: None,
        tools,
        tool_choice: tool_choice_value,
        response_format: None,
    };
    (internal, req.tool_choice.clone())
}

/// 把 IR 响应转换为 Anthropic 响应体。
fn build_anthropic_response(model: &str, resp: InternalChatResponse) -> MessagesResponse {
    let mut content = Vec::new();
    if !resp.content.is_empty() {
        content.push(AnthropicResponseBlock::Text {
            text: resp.content,
        });
    }
    for tc in &resp.tool_calls {
        let input: Value =
            serde_json::from_str(&tc.function.arguments).unwrap_or(Value::Null);
        content.push(AnthropicResponseBlock::ToolUse {
            id: tc.id.clone(),
            name: tc.function.name.clone(),
            input,
        });
    }
    let stop_reason = if !resp.tool_calls.is_empty() {
        Some("tool_use".to_string())
    } else {
        Some(map_stop_reason(&resp.finish_reason))
    };
    MessagesResponse {
        id: resp.id,
        kind: "message",
        role: "assistant",
        content,
        model: model.to_string(),
        stop_reason,
        stop_sequence: None,
        usage: AnthropicUsage {
            input_tokens: resp.prompt_tokens,
            output_tokens: resp.completion_tokens,
        },
    }
}

fn map_stop_reason(s: &str) -> String {
    match s {
        "stop" | "eos" => "end_turn".to_string(),
        "length" | "max_tokens" => "max_tokens".to_string(),
        "stop_sequence" | "stop_sequences" => "stop_sequence".to_string(),
        "tool_calls" | "tool_use" => "tool_use".to_string(),
        other => other.to_string(),
    }
}

// ============== 流式响应 ==============

/// 把侧端 chunk 流转换为 Anthropic 协议 SSE 事件流。
///
/// Anthropic 事件序列（每次请求）：
///   event: message_start      data: {"message":{...start...}}
///   event: content_block_start  data: {"index":0,"content_block":{...}}
///   event: content_block_delta   data: {"index":0,"delta":{...}}
///   ... 多个 delta ...
///   event: content_block_stop   data: {"index":0}
///   （若有多个 block，则继续）
///   event: message_delta       data: {"delta":{"stop_reason":...,"stop_sequence":null},"usage":{...}}
///   event: message_stop        data: {"type":"message_stop"}
fn build_anthropic_sse_stream(
    inner: crate::ipc::ChunkStream,
    model: String,
    tool_choice: Option<AnthropicToolChoice>,
) -> impl Stream<Item = Result<axum::response::sse::Event, Infallible>> {
    use axum::response::sse::Event;
    async_stream::stream! {
        tokio::pin!(inner);

        let message_id = format!("msg_{}", uuid::Uuid::new_v4().simple());
        // 初始 message（含 start usage）
        let message_start = json!({
            "message": {
                "id": message_id,
                "type": "message",
                "role": "assistant",
                "model": model,
                "content": [],
                "stop_reason": null,
                "stop_sequence": null,
                "usage": { "input_tokens": 0, "output_tokens": 0 }
            }
        });
        yield Ok(Event::default()
            .event("message_start")
            .data(message_start.to_string()));

        // 维护打开的 content_block：
        //  - 0..n-1: 已关闭（text 关闭后不再发；tool_use 关闭后也不发）
        //  - last open: 可能是 text（text 模式）或 tool_use（tool 模式）
        //
        // 我们采用"单 block 流式"策略：
        //  - 若 model 给出 text（chunk.delta 非空），发一个 text block
        //  - 若 model 给出 tool_call_deltas，发一个 tool_use block
        //  - 两种 block 不会同时存在（OpenAI delta 协议也如此）
        let mut opened_text = false;
        let mut opened_tool = false;
        let mut current_tool_index: usize = 0;
        let mut prompt_tokens: u32 = 0;
        let mut completion_tokens: u32 = 0;
        // 推迟：tool_choice 字段保留供未来"any"时强制工具调用的扩展用
        let _ = tool_choice;

        while let Some(item) = futures::StreamExt::next(&mut inner).await {
            match item {
                Ok(chunk) => {
                    if chunk.prompt_tokens > prompt_tokens {
                        prompt_tokens = chunk.prompt_tokens;
                    }
                    if chunk.completion_tokens > completion_tokens {
                        completion_tokens = chunk.completion_tokens;
                    }

                    // 1) 文本 delta
                    if !chunk.delta.is_empty() {
                        if !opened_text {
                            let cb = json!({
                                "type": "text",
                                "text": ""
                            });
                            yield Ok(Event::default()
                                .event("content_block_start")
                                .data(json!({
                                    "index": current_tool_index,
                                    "content_block": cb
                                }).to_string()));
                            opened_text = true;
                        }
                        yield Ok(Event::default()
                            .event("content_block_delta")
                            .data(json!({
                                "index": current_tool_index,
                                "delta": { "type": "text_delta", "text": chunk.delta }
                            }).to_string()));
                    }

                    // 2) tool_call_deltas
                    for d in &chunk.tool_call_deltas {
                        if !opened_tool {
                            // content_block_start
                            let name = d.function_name.clone().unwrap_or_default();
                            let id = d.id.clone().unwrap_or_else(|| {
                                format!("toolu_{}", uuid::Uuid::new_v4().simple())
                            });
                            let cb = json!({
                                "type": "tool_use",
                                "id": id,
                                "name": name,
                                "input": {}
                            });
                            yield Ok(Event::default()
                                .event("content_block_start")
                                .data(json!({
                                    "index": current_tool_index,
                                    "content_block": cb
                                }).to_string()));
                            opened_tool = true;
                        }
                        if let Some(args) = &d.arguments_delta {
                            yield Ok(Event::default()
                                .event("content_block_delta")
                                .data(json!({
                                    "index": current_tool_index,
                                    "delta": {
                                        "type": "input_json_delta",
                                        "partial_json": args,
                                    }
                                }).to_string()));
                        }
                    }

                    // 3) 流结束 → 关闭 block + 发 message_delta
                    if chunk.finish_reason.is_some() {
                        if opened_text {
                            yield Ok(Event::default()
                                .event("content_block_stop")
                                .data(json!({ "index": current_tool_index }).to_string()));
                            opened_text = false;
                            current_tool_index += 1;
                        }
                        if opened_tool {
                            yield Ok(Event::default()
                                .event("content_block_stop")
                                .data(json!({ "index": current_tool_index }).to_string()));
                            opened_tool = false;
                            current_tool_index += 1;
                        }
                        let stop_reason = chunk
                            .finish_reason
                            .as_deref()
                            .map(map_stop_reason)
                            .unwrap_or_else(|| "end_turn".to_string());
                        yield Ok(Event::default()
                            .event("message_delta")
                            .data(json!({
                                "delta": {
                                    "stop_reason": stop_reason,
                                    "stop_sequence": null,
                                },
                                "usage": { "output_tokens": completion_tokens }
                            }).to_string()));
                        yield Ok(Event::default()
                            .event("message_stop")
                            .data(json!({ "type": "message_stop" }).to_string()));
                        break;
                    }
                }
                Err(e) => {
                    // 出错：发 error event（Anthropic 没有专门 error 事件，发在 message_delta 后）
                    yield Ok(Event::default()
                        .event("error")
                        .data(json!({ "type": "error", "error": { "message": e.to_string() } }).to_string()));
                    break;
                }
            }
        }

        // 兜底：若正常结束但 finish_reason 缺失（极少），补一个 message_stop
        if opened_text || opened_tool {
            if opened_text {
                yield Ok(Event::default()
                    .event("content_block_stop")
                    .data(json!({ "index": current_tool_index }).to_string()));
            }
            if opened_tool {
                yield Ok(Event::default()
                    .event("content_block_stop")
                    .data(json!({ "index": current_tool_index }).to_string()));
            }
            yield Ok(Event::default()
                .event("message_delta")
                .data(json!({
                    "delta": { "stop_reason": "end_turn", "stop_sequence": null },
                    "usage": { "output_tokens": completion_tokens }
                }).to_string()));
            yield Ok(Event::default()
                .event("message_stop")
                .data(json!({ "type": "message_stop" }).to_string()));
        }
    }
}
