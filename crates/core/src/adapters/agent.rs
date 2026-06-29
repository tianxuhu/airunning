//! Agent 端点（v0.4）：`/v1/agent/chat`、`/v1/tools`、`/v1/tools/execute`。
//!
//! 这是一组对客户端友好的"一站式"接口：
//! - `POST /v1/agent/chat` 接收消息 + 工具集，server 端驱动整段循环，回传完整多轮 messages
//! - `GET  /v1/tools`      列出内置 server 工具（OpenAI 风格）
//! - `POST /v1/tools/execute` 在 server 端单次执行工具

use crate::agent::{self, AgentRequest, AgentResult, TerminationReason};
use crate::error::{AppError, AppResult};
use crate::ipc::Tool;
use crate::state::AppState;
use axum::{extract::State, Json};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

// ---------- /v1/agent/chat ----------

pub async fn agent_chat(
    State(state): State<Arc<AppState>>,
    Json(req): Json<AgentRequest>,
) -> AppResult<Json<AgentChatResponse>> {
    if req.messages.is_empty() {
        return Err(AppError::BadRequest("messages must not be empty".into()));
    }
    let result = agent::run(state, req).await?;
    Ok(Json(AgentChatResponse::from(result)))
}

#[derive(Debug, Serialize)]
pub struct AgentChatResponse {
    pub messages: Vec<crate::ipc::InternalMessage>,
    pub iterations: usize,
    pub final_assistant_index: Option<usize>,
    pub termination: TerminationReason,
    pub tool_invocations: Vec<agent::ToolInvocation>,
}

impl From<AgentResult> for AgentChatResponse {
    fn from(r: AgentResult) -> Self {
        Self {
            messages: r.messages,
            iterations: r.iterations,
            final_assistant_index: r.final_assistant_index,
            termination: r.termination,
            tool_invocations: r.tool_invocations,
        }
    }
}

// ---------- /v1/tools ----------

pub async fn list_tools(
    State(state): State<Arc<AppState>>,
) -> AppResult<Json<serde_json::Value>> {
    let tools: Vec<serde_json::Value> = state
        .tools
        .list()
        .into_iter()
        .map(|t| serde_json::to_value(t).unwrap_or(serde_json::Value::Null))
        .collect();
    Ok(Json(serde_json::json!({ "tools": tools })))
}

// ---------- /v1/tools/execute ----------

#[derive(Debug, Deserialize)]
pub struct ExecuteToolRequest {
    pub name: String,
    #[serde(default)]
    pub arguments: serde_json::Value,
}

#[derive(Debug, Serialize)]
pub struct ExecuteToolResponse {
    pub name: String,
    pub ok: bool,
    pub result: serde_json::Value,
}

pub async fn execute_tool(
    State(state): State<Arc<AppState>>,
    Json(req): Json<ExecuteToolRequest>,
) -> AppResult<Json<ExecuteToolResponse>> {
    match state.tools.execute(&req.name, req.arguments).await {
        Ok(value) => Ok(Json(ExecuteToolResponse {
            name: req.name,
            ok: true,
            result: value,
        })),
        Err(AppError::NotFound(_)) => Err(AppError::NotFound(format!(
            "tool not found: {}",
            req.name
        ))),
        Err(e) => Ok(Json(ExecuteToolResponse {
            name: req.name,
            ok: false,
            result: serde_json::json!({ "error": e.to_string() }),
        })),
    }
}

// ---------- 工具格式转换辅助（供 OpenAI 适配层在落地时使用） ----------

/// 把 OpenAI 风格 `tools` 数组转换为 IR 的 `Tool` 列表。
pub fn convert_openai_tools(
    raw_tools: Vec<serde_json::Value>,
) -> Result<Vec<Tool>, AppError> {
    raw_tools
        .into_iter()
        .map(|t| {
            let function = t
                .get("function")
                .ok_or_else(|| AppError::BadRequest("tool missing 'function'".into()))?;
            let name = function
                .get("name")
                .and_then(|v| v.as_str())
                .ok_or_else(|| AppError::BadRequest("tool.function.name must be string".into()))?
                .to_string();
            let description = function
                .get("description")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string());
            let parameters = function
                .get("parameters")
                .cloned()
                .unwrap_or(serde_json::json!({"type": "object", "properties": {}}));
            Ok(Tool {
                kind: "function".into(),
                function: crate::ipc::ToolFunction {
                    name,
                    description,
                    parameters,
                },
            })
        })
        .collect()
}
