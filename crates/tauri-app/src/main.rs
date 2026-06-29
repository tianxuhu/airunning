//! AIRunning 桌面客户端入口（v0.6）。
//!
//! Windows 平台下阻止额外控制台窗口。

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    airunning_tauri_lib::run();
}
