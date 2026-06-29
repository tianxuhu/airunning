//! 模型预热（v0.9）。
//!
//! 启动主进程时，按 `runtime.prewarm_models` 列表依次触发一次"空 prompt" chat，
//! 让 sidecar 把模型加载到内存。完成后第一个真实请求就是热的，避免首次 token 延迟尖峰。
//!
//! 设计：
//! - 失败不致命：仅打印 warn 日志继续启动
//! - 并发：串行（受 `runtime.max_concurrent_per_model` 限制）
//! - 超时：单次预热最多 5 分钟

use crate::error::AppError;
use crate::ipc::{InternalChatRequest, InternalMessage};
use crate::state::AppState;
use std::sync::Arc;
use std::time::Duration;
use tracing::{info, warn};

pub async fn prewarm(state: Arc<AppState>) {
    let models: Vec<String> = state
        .config
        .runtime
        .prewarm_models
        .iter()
        .filter(|s| !s.is_empty())
        .cloned()
        .collect();
    if models.is_empty() {
        info!("no prewarm models configured, skipping");
        return;
    }
    info!(?models, "prewarming models");
    for model in models {
        let req = InternalChatRequest {
            model: model.clone(),
            messages: vec![InternalMessage {
                role: "user".into(),
                content: "hi".into(),
                tool_calls: vec![],
                tool_call_id: None,
            }],
            temperature: Some(0.0),
            top_p: None,
            top_k: None,
            max_tokens: Some(1),
            stop: vec!["</s>".to_string()],
            stream: false,
            seed: None,
            tools: vec![],
            tool_choice: None,
            response_format: None,
        };
        let res = tokio::time::timeout(
            Duration::from_secs(300),
            state.sidecar.chat(req),
        )
        .await;
        match res {
            Ok(Ok(_)) => info!(%model, "prewarm ok"),
            Ok(Err(e)) => warn!(%model, ?e, "prewarm failed (non-fatal)"),
            Err(_) => warn!(%model, "prewarm timed out (non-fatal)"),
        }
    }
}

/// 触发后端模型加载（用于 `air pull` 之后立即可用）。
pub async fn ensure_loaded(state: &AppState, model: &str) -> Result<(), AppError> {
    let url = format!("{}/internal/models/{}/load", state.sidecar.base_url(), model);
    let resp = state
        .sidecar
        .http_post_json(
            &url,
            &serde_json::json!({ "model": model }),
        )
        .await?;
    if resp.get("ok").and_then(|v| v.as_bool()).unwrap_or(false) {
        Ok(())
    } else {
        Err(AppError::Upstream(format!(
            "model load failed: {}",
            resp
        )))
    }
}
