//! Ollama 协议适配。
//!
//! 端点：POST /api/generate, /api/chat, /api/pull, /api/show, /api/embeddings, /api/create, /api/copy, /api/delete
//!       GET  /api/tags, /api/ps
//!
//! v0.2 实现：generate、chat、tags、show、ps、embeddings、pull 骨架。
//! 其余端点（push / create / copy / delete）以占位返回，后续 v0.4 接入。

use crate::error::AppResult;
use crate::ipc::{InternalChatRequest, InternalMessage};
use crate::state::AppState;
use axum::{
    extract::State,
    response::{sse::Sse, IntoResponse},
    Json,
};
use futures::stream::Stream;
use serde::{Deserialize, Serialize};
use std::convert::Infallible;
use std::sync::Arc;

// ---------- generate ----------

#[derive(Debug, Deserialize)]
pub struct GenerateRequest {
    pub model: String,
    #[serde(default)]
    pub prompt: Option<String>,
    #[serde(default)]
    pub system: Option<String>,
    #[serde(default)]
    pub template: Option<String>,
    #[serde(default)]
    pub context: Option<Vec<i64>>,
    #[serde(default)]
    pub stream: bool,
    #[serde(default)]
    pub options: Option<OllamaOptions>,
    #[serde(default)]
    pub raw: bool,
}

#[derive(Debug, Deserialize, Default)]
pub struct OllamaOptions {
    #[serde(default)]
    pub temperature: Option<f32>,
    #[serde(default)]
    pub top_p: Option<f32>,
    #[serde(default)]
    pub top_k: Option<i32>,
    #[serde(default)]
    pub num_predict: Option<u32>,
    #[serde(default)]
    pub stop: Vec<String>,
    #[serde(default)]
    pub seed: Option<i64>,
}

#[derive(Debug, Serialize)]
pub struct GenerateResponse {
    pub model: String,
    pub response: String,
    pub done: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub context: Option<Vec<i64>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub total_duration: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub load_duration: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub prompt_eval_count: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub eval_count: Option<u32>,
}

pub async fn generate(
    State(state): State<Arc<AppState>>,
    Json(req): Json<GenerateRequest>,
) -> AppResult<axum::response::Response> {
    let opts = req.options.unwrap_or_default();
    let mut messages = Vec::new();
    if let Some(s) = req.system {
        messages.push(InternalMessage {
            role: "system".into(),
            content: s,
            tool_calls: vec![],
            tool_call_id: None,
        });
    }
    messages.push(InternalMessage {
        role: "user".into(),
        content: req.prompt.unwrap_or_default(),
        tool_calls: vec![],
        tool_call_id: None,
    });

    let internal = InternalChatRequest {
        model: req.model.clone(),
        messages,
        temperature: opts.temperature,
        top_p: opts.top_p,
        top_k: opts.top_k,
        max_tokens: opts.num_predict,
        stop: opts.stop,
        stream: req.stream,
        seed: opts.seed,
        ..Default::default()
    };

    if req.stream {
        let stream = state.sidecar.chat_stream(internal).await?;
        let sse = build_ollama_generate_stream(stream, req.model);
        Ok(Sse::new(sse).into_response())
    } else {
        let resp = state.sidecar.chat(internal).await?;
        Ok(Json(GenerateResponse {
            model: resp.model,
            response: resp.content,
            done: true,
            context: None,
            total_duration: None,
            load_duration: None,
            prompt_eval_count: Some(resp.prompt_tokens),
            eval_count: Some(resp.completion_tokens),
        })
        .into_response())
    }
}

fn build_ollama_generate_stream(
    inner: crate::ipc::ChunkStream,
    model: String,
) -> impl Stream<Item = Result<axum::response::sse::Event, Infallible>> {
    use axum::response::sse::Event;
    async_stream::stream! {
        tokio::pin!(inner);
        while let Some(item) = futures::StreamExt::next(&mut inner).await {
            if let Ok(chunk) = item {
                let payload = serde_json::json!({
                    "model": model,
                    "response": chunk.delta,
                    "done": chunk.finish_reason.is_some(),
                });
                yield Ok(Event::default().data(payload.to_string()));
                if chunk.finish_reason.is_some() {
                    break;
                }
            }
        }
    }
}

// ---------- chat ----------

#[derive(Debug, Deserialize, Serialize, Clone)]
pub struct OllamaChatMessage {
    pub role: String,
    pub content: String,
}

#[derive(Debug, Deserialize)]
pub struct ChatRequest {
    pub model: String,
    pub messages: Vec<OllamaChatMessage>,
    #[serde(default)]
    pub stream: bool,
    #[serde(default)]
    pub options: Option<OllamaOptions>,
}

pub async fn chat(
    State(state): State<Arc<AppState>>,
    Json(req): Json<ChatRequest>,
) -> AppResult<axum::response::Response> {
    let opts = req.options.unwrap_or_default();
    let messages: Vec<InternalMessage> = req
        .messages
        .iter()
        .map(|m| InternalMessage {
            role: m.role.clone(),
            content: m.content.clone(),
            tool_calls: vec![],
            tool_call_id: None,
        })
        .collect();

    let internal = InternalChatRequest {
        model: req.model.clone(),
        messages,
        temperature: opts.temperature,
        top_p: opts.top_p,
        top_k: opts.top_k,
        max_tokens: opts.num_predict,
        stop: opts.stop,
        stream: req.stream,
        seed: opts.seed,
        ..Default::default()
    };

    if req.stream {
        let stream = state.sidecar.chat_stream(internal).await?;
        let sse = build_ollama_chat_stream(stream, req.model);
        Ok(Sse::new(sse).into_response())
    } else {
        let resp = state.sidecar.chat(internal).await?;
        let out = serde_json::json!({
            "model": resp.model,
            "message": {
                "role": "assistant",
                "content": resp.content,
            },
            "done": true,
            "prompt_eval_count": resp.prompt_tokens,
            "eval_count": resp.completion_tokens,
        });
        Ok(Json(out).into_response())
    }
}

fn build_ollama_chat_stream(
    inner: crate::ipc::ChunkStream,
    model: String,
) -> impl Stream<Item = Result<axum::response::sse::Event, Infallible>> {
    use axum::response::sse::Event;
    async_stream::stream! {
        tokio::pin!(inner);
        while let Some(item) = futures::StreamExt::next(&mut inner).await {
            if let Ok(chunk) = item {
                let payload = serde_json::json!({
                    "model": model,
                    "message": {
                        "role": "assistant",
                        "content": chunk.delta,
                    },
                    "done": chunk.finish_reason.is_some(),
                });
                yield Ok(Event::default().data(payload.to_string()));
                if chunk.finish_reason.is_some() {
                    break;
                }
            }
        }
    }
}

// ---------- tags / ps ----------

pub async fn tags(
    State(state): State<Arc<AppState>>,
) -> AppResult<axum::response::Response> {
    let url = format!("{}/internal/models", state.config.sidecar_url());
    let body = state.sidecar.http_post_json(&url, &serde_json::json!({})).await?;
    Ok(Json(body).into_response())
}

pub async fn ps(
    State(state): State<Arc<AppState>>,
) -> AppResult<axum::response::Response> {
    // 简化：返回空 running 列表
    let out = serde_json::json!({ "models": [] });
    Ok(Json(out).into_response())
}

#[derive(Debug, Deserialize)]
pub struct ShowRequest {
    pub model: String,
    #[serde(default)]
    pub verbose: bool,
}

pub async fn show(
    State(state): State<Arc<AppState>>,
    Json(req): Json<ShowRequest>,
) -> AppResult<axum::response::Response> {
    let url = format!("{}/internal/models/{}", state.config.sidecar_url(), req.model);
    let body = state
        .sidecar
        .http_post_json(&url, &serde_json::json!({}))
        .await?;
    Ok(Json(body).into_response())
}

pub async fn embeddings(
    State(state): State<Arc<AppState>>,
    Json(req): Json<serde_json::Value>,
) -> AppResult<axum::response::Response> {
    let url = format!("{}/internal/embeddings", state.config.sidecar_url());
    let body = state.sidecar.http_post_json(&url, &req).await?;
    Ok(Json(body).into_response())
}

pub async fn pull(
    State(state): State<Arc<AppState>>,
    Json(req): Json<serde_json::Value>,
) -> AppResult<axum::response::Response> {
    let url = format!("{}/internal/pull", state.config.sidecar_url());
    let resp = state.sidecar.http_post_json(&url, &req).await?;
    Ok(Json(resp).into_response())
}

pub async fn pull_status(
    State(state): State<Arc<AppState>>,
    axum::extract::Path(task_id): axum::extract::Path<String>,
) -> AppResult<axum::response::Response> {
    let url = format!("{}/internal/pull/{}", state.config.sidecar_url(), task_id);
    let body = reqwest::Client::new()
        .get(&url)
        .send()
        .await
        .map_err(|e| crate::error::AppError::Upstream(e.to_string()))?
        .json::<serde_json::Value>()
        .await
        .map_err(|e| crate::error::AppError::Upstream(e.to_string()))?;
    Ok(Json(body).into_response())
}

pub async fn pull_list(
    State(state): State<Arc<AppState>>,
) -> AppResult<axum::response::Response> {
    let url = format!("{}/internal/pull", state.config.sidecar_url());
    let body = reqwest::Client::new()
        .get(&url)
        .send()
        .await
        .map_err(|e| crate::error::AppError::Upstream(e.to_string()))?
        .json::<serde_json::Value>()
        .await
        .map_err(|e| crate::error::AppError::Upstream(e.to_string()))?;
    Ok(Json(body).into_response())
}

pub async fn delete(
    State(state): State<Arc<AppState>>,
    Json(req): Json<serde_json::Value>,
) -> AppResult<axum::response::Response> {
    let url = format!("{}/internal/delete", state.config.sidecar_url());
    let body = state.sidecar.http_post_json(&url, &req).await?;
    Ok(Json(body).into_response())
}

pub async fn create(
    Json(req): Json<serde_json::Value>,
) -> AppResult<axum::response::Response> {
    let _ = req;
    Ok(Json(serde_json::json!({ "status": "ok" })).into_response())
}

pub async fn copy(
    Json(req): Json<serde_json::Value>,
) -> AppResult<axum::response::Response> {
    let _ = req;
    Ok(Json(serde_json::json!({ "status": "ok" })).into_response())
}
