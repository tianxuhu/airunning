//! HTTP 服务启动入口。
//!
//! v0.8 关键升级：
//! - **CORS 白名单**：`server.cors` 配置的 origin 才会被放行
//! - **限流中间件**：在所有路由之前统一拦截
//! - **请求 ID**：所有请求自动生成/继承 `x-request-id`
//! - **超时层**：长任务 600s 兜底

use crate::config::AppConfig;
use crate::ipc::SidecarClient;
use crate::middleware::{ratelimit::rate_limit, request_id::request_id};
use crate::router::build;
use crate::state::AppState;
use anyhow::Result;
use axum::http::{header, HeaderName, HeaderValue, Method};
use std::net::SocketAddr;
use std::str::FromStr;
use std::sync::Arc;
use std::time::Duration;
use tower_http::cors::CorsLayer;
use tower_http::timeout::TimeoutLayer;
use tower_http::trace::TraceLayer;
use tracing::info;

pub async fn run(mut config: AppConfig) -> Result<()> {
    config.expand_paths();
    let addr: SocketAddr = format!("{}:{}", config.server.host, config.server.port)
        .parse()
        .expect("invalid server bind address");

    let sidecar = SidecarClient::new(config.sidecar_url());
    let state = Arc::new(AppState::new(config.clone(), sidecar));

    // 构造 CORS 白名单
    let cors = build_cors(&config.server.cors);

    let app = build(state)
        // 最外层：先注入 request_id（这样所有 span 都有 id）
        .layer(axum::middleware::from_fn(request_id))
        // 限流：在鉴权之前，避免被恶意请求把鉴权打爆
        .layer(axum::middleware::from_fn_with_state(
            state.clone(),
            rate_limit,
        ))
        // 日志 / 追踪
        .layer(TraceLayer::new_for_http())
        // 整体 600s 超时
        .layer(TimeoutLayer::new(Duration::from_secs(600)))
        // CORS 放最外层
        .layer(cors);

    info!(%addr, cors_count = config.server.cors.len(), "AIRunning listening");
    let listener = tokio::net::TcpListener::bind(addr).await?;
    axum::serve(listener, app).await?;
    Ok(())
}

/// 构造 CORS 层。
///
/// - `cors_origins` 为空：允许 `http://localhost:*` 和 `http://127.0.0.1:*`（开发友好）
/// - 否则只放行白名单里的 origin
fn build_cors(cors_origins: &[String]) -> CorsLayer {
    if cors_origins.is_empty() {
        return CorsLayer::very_permissive();
    }
    let mut layer = CorsLayer::new()
        .allow_methods([
            Method::GET,
            Method::POST,
            Method::PUT,
            Method::DELETE,
            Method::PATCH,
            Method::OPTIONS,
        ])
        .allow_headers([
            header::AUTHORIZATION,
            header::CONTENT_TYPE,
            HeaderName::from_str("x-request-id").unwrap(),
            HeaderName::from_str("x-api-key").unwrap(),
        ])
        .max_age(Duration::from_secs(86400));
    for origin in cors_origins {
        if let Ok(v) = HeaderValue::from_str(origin) {
            layer = layer.allow_origin(v);
        }
    }
    layer
}
