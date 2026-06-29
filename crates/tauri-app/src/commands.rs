//! Tauri command 集合：暴露给前端 JS 调用的 Rust 函数。

use crate::gpu::GpuInfo;
use crate::AppContext;
use serde::Serialize;
use tauri::{AppHandle, Manager, State};

#[derive(Debug, Serialize)]
pub struct StatusPayload {
    pub core_running: bool,
    pub core_pid: u32,
    pub core_owned: bool,
    pub gpu: GpuInfo,
    pub web_ui_url: String,
}

#[tauri::command]
pub fn get_status(ctx: State<AppContext>) -> StatusPayload {
    StatusPayload {
        core_running: ctx.process.is_running(),
        core_pid: ctx.process.pid(),
        core_owned: ctx.process.pid() != 0,
        gpu: ctx.gpu.clone(),
        web_ui_url: "http://127.0.0.1:11434/".into(),
    }
}

#[tauri::command]
pub async fn start_core(
    app: AppHandle,
    ctx: State<'_, AppContext>,
) -> Result<(), String> {
    ctx.process
        .spawn_if_needed(&app)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn stop_core(ctx: State<'_, AppContext>) -> Result<(), String> {
    ctx.process.stop().await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn restart_core(
    app: AppHandle,
    ctx: State<'_, AppContext>,
) -> Result<(), String> {
    ctx.process.stop().await.map_err(|e| e.to_string())?;
    ctx.process
        .spawn_if_needed(&app)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn get_gpu_info(ctx: State<AppContext>) -> GpuInfo {
    ctx.gpu.clone()
}

#[tauri::command]
pub fn open_web_ui(app: AppHandle) -> Result<(), String> {
    use tauri::api::shell;
    shell::open("http://127.0.0.1:11434/", None).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn quit_app(app: AppHandle) {
    app.exit(0);
}
