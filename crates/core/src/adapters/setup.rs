//! 设置 / 首启 / 拉取任务 API。
//!
//! 全部代理到 Python sidecar 的 `/internal/setup/*` 与 `/internal/pull/*`。

use crate::error::{AppError, AppResult};
use crate::state::AppState;
use axum::{
    extract::{Path, State},
    Json,
};
use std::sync::Arc;

/// GET /setup/status
pub async fn status(State(state): State<Arc<AppState>>) -> AppResult<Json<serde_json::Value>> {
    let url = format!("{}/internal/setup/status", state.config.sidecar_url());
    let body = reqwest::Client::new()
        .get(&url)
        .send()
        .await
        .map_err(|e| AppError::Upstream(e.to_string()))?
        .json::<serde_json::Value>()
        .await
        .map_err(|e| AppError::Upstream(e.to_string()))?;
    Ok(Json(body))
}

/// POST /setup/complete
pub async fn complete(
    State(state): State<Arc<AppState>>,
    Json(body): Json<serde_json::Value>,
) -> AppResult<Json<serde_json::Value>> {
    let url = format!("{}/internal/setup/complete", state.config.sidecar_url());
    let resp = state.sidecar.http_post_json(&url, &body).await?;
    Ok(Json(resp))
}

/// GET /setup/catalog
pub async fn catalog(State(state): State<Arc<AppState>>) -> AppResult<Json<serde_json::Value>> {
    let url = format!("{}/internal/catalog", state.config.sidecar_url());
    let body = reqwest::Client::new()
        .get(&url)
        .send()
        .await
        .map_err(|e| AppError::Upstream(e.to_string()))?
        .json::<serde_json::Value>()
        .await
        .map_err(|e| AppError::Upstream(e.to_string()))?;
    Ok(Json(body))
}

/// GET /setup/pull/:task_id
pub async fn pull_status(
    State(state): State<Arc<AppState>>,
    Path(task_id): Path<String>,
) -> AppResult<Json<serde_json::Value>> {
    let url = format!("{}/internal/pull/{}", state.config.sidecar_url(), task_id);
    let body = reqwest::Client::new()
        .get(&url)
        .send()
        .await
        .map_err(|e| AppError::Upstream(e.to_string()))?
        .json::<serde_json::Value>()
        .await
        .map_err(|e| AppError::Upstream(e.to_string()))?;
    Ok(Json(body))
}
