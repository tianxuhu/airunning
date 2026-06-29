//! AIRunning 主进程入口
//!
//! 启动 axum HTTP 网关；可选拉起 Python 推理 sidecar；可选预热模型。

use airunning_core::{config::AppConfig, prewarm, server, sidecar, state::AppState, telemetry};
use anyhow::Result;
use std::path::PathBuf;
use std::sync::Arc;
use tracing::info;

#[tokio::main]
async fn main() -> Result<()> {
    // 1. 加载配置（优先 ./config.yaml，其次 ~/.airunning/config.yaml）
    let config_path = std::env::var("AIRUNNING_CONFIG")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("config.yaml"));
    let config = AppConfig::load(&config_path)?;
    info!(?config_path, "config loaded");

    // 2. 初始化日志
    let json_logs = std::env::var("AIRUNNING_LOG_FORMAT")
        .map(|v| v.eq_ignore_ascii_case("json"))
        .unwrap_or(false);
    telemetry::init_with_format(&config.log_level, json_logs);

    // 3. 启动 Python 推理 sidecar（如启用）
    let mut sidecar_handle = if config.sidecar.enabled && config.sidecar.auto_start {
        Some(sidecar::spawn(&config).await?)
    } else {
        None
    };

    // 4. 启动 HTTP 服务（构造 AppState 时会创建 RateLimiter + LRU Cache + CircuitBreaker）
    let server_handle = {
        let cfg = config.clone();
        tokio::spawn(async move {
            if let Err(e) = server::run(cfg).await {
                tracing::error!(?e, "server crashed");
            }
        })
    };

    // 5. 模型预热（v0.9）：等 HTTP 服务起来后再触发，便于 /readyz 探测
    tokio::time::sleep(std::time::Duration::from_millis(500)).await;
    if !config.runtime.prewarm_models.is_empty() {
        let state = Arc::new(AppState::new(
            config.clone(),
            airunning_core::ipc::SidecarClient::new(config.sidecar_url()),
        ));
        prewarm::prewarm(state).await;
    }

    // 6. 阻塞等待 server task
    server_handle.await?;

    // 7. 退出前清理 sidecar
    if let Some(handle) = sidecar_handle.take() {
        let _ = handle.shutdown().await;
    }
    Ok(())
}
