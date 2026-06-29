//! 服务端 Agent 循环（v0.4）。
//!
//! 与客户端循环相比，服务端循环能直接执行 server-side 工具，并把整段多轮对话
//! 一次性回给调用方。对 OpenAI 客户端更友好：他们只需发一次请求拿结果。
//!
//! 流程：
//! 1. 拿当前 `messages` 调侧端 chat
//! 2. 若响应中无 `tool_calls`（finish_reason != "tool_calls"），结束
//! 3. 否则，对每个 tool_call 在 `ToolRegistry` 里找对应内置工具，串行或并发执行
//! 4. 把工具结果作为 `role="tool"` 消息追加，循环进入下一轮
//! 5. 超过 `max_iterations` 或总耗时超过上限时中止

use crate::error::{AppError, AppResult};
use crate::ipc::{InternalChatRequest, InternalChatResponse, InternalMessage, Tool, ToolCall};
use crate::state::AppState;
use crate::tools::ToolRegistry;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Agent 循环最多迭代次数（防止死循环或失控）。
pub const DEFAULT_MAX_ITERATIONS: usize = 8;
/// 单次 Agent 调用总时间上限。
pub const DEFAULT_MAX_DURATION: Duration = Duration::from_secs(300);

/// 循环结束后对外回传的多轮对话 + 元数据。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentResult {
    /// 全部消息（含 system / user / assistant / tool）。
    pub messages: Vec<InternalMessage>,
    /// 触发的迭代次数。
    pub iterations: usize,
    /// 最终 assistant 消息的索引（若循环以"无 tool_call"自然结束）。
    pub final_assistant_index: Option<usize>,
    /// 每一步执行工具的元数据（按发生顺序）。
    pub tool_invocations: Vec<ToolInvocation>,
    /// 终止原因。
    pub termination: TerminationReason,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolInvocation {
    pub iteration: usize,
    pub tool_call_id: String,
    pub name: String,
    pub arguments: serde_json::Value,
    /// 工具返回值（成功）或错误消息。
    pub result: serde_json::Value,
    /// 单次工具执行耗时（毫秒）。
    pub elapsed_ms: u64,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum TerminationReason {
    /// 模型在某一轮未发起 tool_call，自然结束。
    Completed,
    /// 达到 max_iterations 仍未拿到最终答复。
    MaxIterationsReached,
    /// 总耗时超过 max_duration。
    Timeout,
    /// 模型点名了一个不存在的工具。
    UnknownTool,
    /// 工具执行失败。
    ToolFailed,
    /// 上游错误。
    Upstream,
}

/// 单轮参数。
#[derive(Debug, Clone, Deserialize)]
pub struct AgentRequest {
    pub model: String,
    pub messages: Vec<InternalMessage>,
    #[serde(default)]
    pub temperature: Option<f32>,
    #[serde(default)]
    pub top_p: Option<f32>,
    #[serde(default)]
    pub max_tokens: Option<u32>,
    /// 注入给模型的工具集合。空数组表示不开启工具。
    #[serde(default)]
    pub tools: Vec<Tool>,
    /// 客户端声明的"我会在自己侧执行"的工具名。
    /// 循环中遇到这些名称时，不在服务端执行，改为回传一个"未在服务端执行"的占位结果。
    #[serde(default)]
    pub client_tool_names: Vec<String>,
    #[serde(default)]
    pub max_iterations: Option<usize>,
    #[serde(default)]
    pub max_duration_secs: Option<u64>,
}

/// 驱动一次完整的 Agent 循环。
pub async fn run(state: Arc<AppState>, req: AgentRequest) -> AppResult<AgentResult> {
    let registry = state.tools.clone();
    let max_iter = req.max_iterations.unwrap_or(DEFAULT_MAX_ITERATIONS).max(1);
    let max_dur = req
        .max_duration_secs
        .map(Duration::from_secs)
        .unwrap_or(DEFAULT_MAX_DURATION);

    let start = Instant::now();
    let mut messages = req.messages.clone();
    let mut invocations = Vec::new();
    let mut final_assistant_index = None;

    for iteration in 0..max_iter {
        if start.elapsed() > max_dur {
            return Ok(AgentResult {
                messages,
                iterations: iteration,
                final_assistant_index,
                tool_invocations: invocations,
                termination: TerminationReason::Timeout,
            });
        }

        // 调一次侧端
        let internal = InternalChatRequest {
            model: req.model.clone(),
            messages: messages.clone(),
            temperature: req.temperature,
            top_p: req.top_p,
            top_k: None,
            max_tokens: req.max_tokens,
            stop: vec![],
            stream: false,
            seed: None,
            tools: req.tools.clone(),
            tool_choice: Some(serde_json::json!("auto")),
            response_format: None,
        };

        let resp = match state.sidecar.chat(internal).await {
            Ok(r) => r,
            Err(_) => {
                return Ok(AgentResult {
                    messages,
                    iterations: iteration,
                    final_assistant_index,
                    tool_invocations: invocations,
                    termination: TerminationReason::Upstream,
                });
            }
        };

        // 模型没发起 tool_call → 收尾
        if resp.tool_calls.is_empty() {
            let assistant = InternalMessage {
                role: "assistant".into(),
                content: resp.content,
                tool_calls: vec![],
                tool_call_id: None,
            };
            messages.push(assistant.clone());
            final_assistant_index = Some(messages.len() - 1);
            return Ok(AgentResult {
                messages,
                iterations: iteration + 1,
                final_assistant_index,
                tool_invocations: invocations,
                termination: TerminationReason::Completed,
            });
        }

        // 把 assistant(tool_calls) 落进历史
        let assistant = InternalMessage {
            role: "assistant".into(),
            content: resp.content.clone(),
            tool_calls: resp.tool_calls.clone(),
            tool_call_id: None,
        };
        messages.push(assistant);

        // 串行执行每个 tool_call（顺序保证与模型输出一致；并发可以加 futures::join_all）
        let mut all_failed = false;
        let mut unknown = false;
        for tc in &resp.tool_calls {
            let args = parse_tool_args(&tc.function.arguments);
            let call_start = Instant::now();
            let (result_value, ok) = execute_one(
                &registry,
                &tc.function.name,
                args.clone(),
                &req.client_tool_names,
            )
            .await;
            let elapsed = call_start.elapsed().as_millis() as u64;

            invocations.push(ToolInvocation {
                iteration,
                tool_call_id: tc.id.clone(),
                name: tc.function.name.clone(),
                arguments: args,
                result: result_value.clone(),
                elapsed_ms: elapsed,
            });

            // 失败信息以结构化形式回给模型，便于它做兜底
            let tool_content = if ok {
                serde_json::to_string(&result_value)
                    .unwrap_or_else(|_| result_value.to_string())
            } else {
                let err_msg = result_value
                    .get("error")
                    .and_then(|v| v.as_str())
                    .unwrap_or("tool failed");
                serde_json::to_string(&json!({ "ok": false, "error": err_msg }))
                    .unwrap_or_else(|_| err_msg.to_string())
            };

            messages.push(InternalMessage {
                role: "tool".into(),
                content: tool_content,
                tool_calls: vec![],
                tool_call_id: Some(tc.id.clone()),
            });

            if !ok {
                let err_kind = result_value
                    .get("error_kind")
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                if err_kind == "unknown_tool" {
                    unknown = true;
                } else {
                    all_failed = true;
                }
            }
        }

        if unknown {
            return Ok(AgentResult {
                messages,
                iterations: iteration + 1,
                final_assistant_index,
                tool_invocations: invocations,
                termination: TerminationReason::UnknownTool,
            });
        }
        if all_failed {
            return Ok(AgentResult {
                messages,
                iterations: iteration + 1,
                final_assistant_index,
                tool_invocations: invocations,
                termination: TerminationReason::ToolFailed,
            });
        }
    }

    Ok(AgentResult {
        messages,
        iterations: max_iter,
        final_assistant_index,
        tool_invocations: invocations,
        termination: TerminationReason::MaxIterationsReached,
    })
}

async fn execute_one(
    registry: &ToolRegistry,
    name: &str,
    args: serde_json::Value,
    client_tool_names: &[String],
) -> (serde_json::Value, bool) {
    if client_tool_names.iter().any(|n| n == name) {
        return (
            json!({
                "error": format!("tool '{name}' is a client-side tool and was not executed by the server"),
                "error_kind": "client_only",
            }),
            false,
        );
    }
    match registry.execute(name, args).await {
        Ok(v) => (v, true),
        Err(AppError::NotFound(_)) => (
            json!({
                "error": format!("tool '{name}' is not available on the server"),
                "error_kind": "unknown_tool",
            }),
            false,
        ),
        Err(e) => (
            json!({
                "error": e.to_string(),
                "error_kind": "execution_error",
            }),
            false,
        ),
    }
}

fn parse_tool_args(raw: &str) -> serde_json::Value {
    serde_json::from_str(raw).unwrap_or(serde_json::Value::Null)
}

/// 给定 `InternalChatResponse`，若其中有 tool_call，按 OpenAI 协议渲染成对外的
/// 工具调用描述。可由 adapter 直接复用。
pub fn tool_calls_to_openai(calls: &[ToolCall]) -> Vec<serde_json::Value> {
    calls
        .iter()
        .map(|tc| {
            serde_json::json!({
                "id": tc.id,
                "type": "function",
                "function": {
                    "name": tc.function.name,
                    "arguments": tc.function.arguments,
                }
            })
        })
        .collect()
}

#[allow(dead_code)]
fn _silence_unused_warnings() {
    // 保持 InternalChatResponse / ToolCall 引用以防 warning
    let _ = InternalChatResponse {
        id: String::new(),
        model: String::new(),
        content: String::new(),
        prompt_tokens: 0,
        completion_tokens: 0,
        finish_reason: String::new(),
        tool_calls: vec![],
    };
    let _ = ToolCall {
        id: String::new(),
        kind: "function".into(),
        function: crate::ipc::ToolCallFunction {
            name: String::new(),
            arguments: String::new(),
        },
    };
}
