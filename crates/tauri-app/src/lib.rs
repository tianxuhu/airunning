//! AIRunning 桌面客户端业务逻辑（v0.6）。
//!
//! 核心职责：
//! 1. 启动时确保 `airunning-core` 子进程在跑（spawn 或 attach）
//! 2. 监听系统托盘菜单事件（打开 / 模型 / 退出）
//! 3. 暴露 Tauri command：启停、状态、模型拉取代理
//! 4. 关闭时优雅 kill 子进程

mod commands;
mod gpu;
mod process;
mod tray;

use process::ProcessManager;
use std::sync::Arc;
use tauri::Manager;

/// Tauri 应用上下文，持有子进程管理器。
pub struct AppContext {
    pub process: Arc<ProcessManager>,
    pub gpu: gpu::GpuInfo,
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();
    log::info!("AIRunning desktop client v0.6 starting…");

    let gpu = gpu::detect();
    log::info!(
        "GPU detection: vendor={:?} name={:?} driver={:?} api={:?}",
        gpu.vendor,
        gpu.name,
        gpu.driver_version,
        gpu.api
    );

    tauri::Builder::default()
        .plugin(tauri_plugin_shell::init())
        .plugin(tauri_plugin_process::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_fs::init())
        .setup(move |app| {
            let process = Arc::new(ProcessManager::new());
            // 异步启动主进程子进程，不阻塞 UI
            let app_handle = app.handle().clone();
            let proc = process.clone();
            tauri::async_runtime::spawn(async move {
                if let Err(e) = proc.spawn_if_needed(&app_handle).await {
                    log::error!("failed to spawn airunning-core: {e}");
                }
            });
            app.manage(AppContext {
                process,
                gpu,
            });
            Ok(())
        })
        .system_tray(tray::build())
        .on_system_tray_event(tray::handle_event)
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                // 关闭窗口 → 隐藏到托盘（不退出）
                let _ = window.hide();
                api.prevent_close();
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_status,
            commands::start_core,
            commands::stop_core,
            commands::restart_core,
            commands::get_gpu_info,
            commands::open_web_ui,
            commands::quit_app,
        ])
        .build(tauri::generate_context!())
        .expect("error while building tauri application")
        .run(|app_handle, event| {
            if let tauri::RunEvent::ExitRequested { api, .. } = event {
                // 退出请求：先杀子进程再走系统流程
                if let Some(ctx) = app_handle.try_state::<AppContext>() {
                    log::info!("exit requested, killing airunning-core…");
                    let proc = ctx.process.clone();
                    tauri::async_runtime::block_on(async move {
                        proc.stop().await;
                    });
                }
                api.prevent_exit();
                // 这里用 ::exit() 真正退出；上面 prevent_exit 只阻止默认流程
                std::process::exit(0);
            }
        });
}
