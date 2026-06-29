//! Python 推理 sidecar 进程管理。
//!
//! v0.2 阶段使用子进程 + HTTP localhost 与 Python 网关通信。
//! v0.3+ 计划替换为 gRPC over UDS / Named Pipe。

use crate::config::AppConfig;
use anyhow::{anyhow, Context, Result};
use std::process::Stdio;
use tokio::process::{Child, Command};
use tracing::{info, warn};

/// sidecar 句柄；析构 / 显式 shutdown 时终止子进程。
pub struct SidecarHandle {
    child: Option<Child>,
}

impl SidecarHandle {
    pub async fn shutdown(mut self) -> Result<()> {
        if let Some(mut child) = self.child.take() {
            info!("shutting down sidecar (pid={:?})", child.id());
            // 先尝试优雅退出
            if let Err(e) = child.start_kill() {
                warn!("kill sidecar failed: {e}");
            }
            let _ = child.wait().await;
        }
        Ok(())
    }
}

impl Drop for SidecarHandle {
    fn drop(&mut self) {
        if let Some(child) = self.child.as_mut() {
            let _ = child.start_kill();
        }
    }
}

/// 启动 sidecar 子进程并等待健康检查通过。
pub async fn spawn(config: &AppConfig) -> Result<SidecarHandle> {
    let python = &config.sidecar.python_path;
    let gateway_module = "inference_gateway.server:app";
    let host = &config.sidecar.host;
    let port = config.sidecar.port;

    info!(python, gateway_module, host, port, "starting python sidecar");

    let mut cmd = Command::new(python);
    cmd.arg("-m")
        .arg("uvicorn")
        .arg(gateway_module)
        .arg("--host")
        .arg(host)
        .arg("--port")
        .arg(port.to_string())
        .env("AIRUNNING_MODELS_DIR", &config.storage.models_dir)
        .env("AIRUNNING_DEFAULT_BACKEND", &config.runtime.backend)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    let child = cmd
        .spawn()
        .with_context(|| format!("failed to spawn sidecar via `{python}`"))?;

    let mut handle = SidecarHandle { child: Some(child) };

    // 等待 sidecar 启动
    let health_url = format!("http://{}:{}/healthz", host, port);
    let deadline = std::time::Duration::from_secs(config.sidecar.start_timeout);
    let started = std::time::Instant::now();

    while started.elapsed() < deadline {
        if let Some(child) = handle.child.as_ref() {
            if let Ok(Some(status)) = child.try_wait() {
                return Err(anyhow!(
                    "sidecar exited prematurely with status: {status}"
                ));
            }
        }
        match reqwest::Client::new()
            .get(&health_url)
            .timeout(std::time::Duration::from_secs(2))
            .send()
            .await
        {
            Ok(resp) if resp.status().is_success() => {
                info!("sidecar is healthy at {health_url}");
                return Ok(handle);
            }
            _ => {
                tokio::time::sleep(std::time::Duration::from_millis(500)).await;
            }
        }
    }

    Err(anyhow!(
        "sidecar did not become healthy within {deadline:?}"
    ))
}
