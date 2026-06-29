//! axum 路由注册。

use crate::adapters::{agent, anthropic, gemini, ollama, openai, setup};
use crate::auth::require_auth;
use crate::error::AppError;
use crate::state::AppState;
use axum::{
    middleware,
    response::IntoResponse,
    routing::{get, post},
    Json, Router,
};
use std::sync::Arc;
use std::time::Instant;

pub fn build(state: Arc<AppState>) -> Router {
    // 需要鉴权的子路由
    let protected = Router::new()
        // OpenAI
        .route("/v1/chat/completions", post(openai::chat_completions))
        .route("/v1/completions", post(openai::completions))
        .route("/v1/embeddings", post(openai::embeddings))
        .route("/v1/models", get(openai::list_models))
        .route("/v1/models/:model", get(openai::retrieve_model))
        // Agent & tools（v0.4）
        .route("/v1/agent/chat", post(agent::agent_chat))
        .route("/v1/tools", get(agent::list_tools))
        .route("/v1/tools/execute", post(agent::execute_tool))
        // Anthropic
        .route("/v1/messages", post(anthropic::messages))
        // Gemini
        .route(
            "/v1beta/models/:model/:action",
            post(gemini::generate_content),
        )
        // Ollama
        .route("/api/generate", post(ollama::generate))
        .route("/api/chat", post(ollama::chat))
        .route("/api/tags", get(ollama::tags))
        .route("/api/show", post(ollama::show))
        .route("/api/ps", get(ollama::ps))
        .route("/api/embeddings", post(ollama::embeddings))
        .route("/api/pull", post(ollama::pull))
        .route("/api/pull/:task_id", get(ollama::pull_status))
        .route("/api/delete", post(ollama::delete))
        .route("/api/create", post(ollama::create))
        .route("/api/copy", post(ollama::copy))
        // Setup / catalog（不强制鉴权，便于首次使用）
        .route("/setup/status", get(setup::status))
        .route("/setup/complete", post(setup::complete))
        .route("/setup/catalog", get(setup::catalog))
        .route("/setup/pull/:task_id", get(setup::pull_status))
        .route_layer(middleware::from_fn_with_state(
            state.clone(),
            require_auth,
        ));

    // 公开路由
    let public = Router::new()
        .route("/healthz", get(healthz))
        .route("/readyz", get(readyz))
        .route("/metrics", get(metrics_handler))
        .route("/", get(root_info));

    Router::new()
        .merge(protected)
        .merge(public)
        .with_state(state)
        .layer(middleware::from_fn(track_metrics))
}

async fn root_info() -> impl IntoResponse {
    Json(serde_json::json!({
        "name": "AIRunning",
        "version": env!("CARGO_PKG_VERSION"),
        "status": "ok",
    }))
}

async fn healthz() -> impl IntoResponse {
    Json(serde_json::json!({ "status": "ok" }))
}

async fn readyz(
    axum::extract::State(state): axum::extract::State<Arc<AppState>>,
) -> Result<impl IntoResponse, AppError> {
    let ok = state.sidecar.health().await.unwrap_or(false);
    if ok {
        Ok(Json(serde_json::json!({ "status": "ready" })))
    } else {
        Err(AppError::ModelNotLoaded("sidecar not ready".into()))
    }
}

async fn metrics_handler() -> impl IntoResponse {
    let body = crate::metrics::render();
    (
        [(
            axum::http::header::CONTENT_TYPE,
            "text/plain; version=0.0.4",
        )],
        body,
    )
}

async fn track_metrics(req: axum::extract::Request, next: axum::middleware::Next) -> Response {
    let start = Instant::now();
    crate::metrics::metrics().requests_total.inc();
    crate::metrics::metrics().active_requests.inc();
    let resp = next.run(req).await;
    crate::metrics::metrics()
        .request_duration
        .observe(start.elapsed().as_secs_f64());
    crate::metrics::metrics().active_requests.dec();
    resp
}
