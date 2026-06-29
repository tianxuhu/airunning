//! 系统托盘（v0.6）。
//!
//! 菜单：打开主窗口 / 重新启动主进程 / 退出

use tauri::{
    menu::{Menu, MenuItem, PredefinedMenuItem},
    AppHandle, Manager, SystemTray, SystemTrayEvent, SystemTrayMenu,
};

pub fn build() -> SystemTray {
    let open = MenuItem::with_id("open", "打开 AIRunning", true, None::<&str>).unwrap();
    let restart = MenuItem::with_id("restart", "重启主进程", true, None::<&str>).unwrap();
    let separator = PredefinedMenuItem::Separator(None);
    let quit = MenuItem::with_id("quit", "退出", true, None::<&str>).unwrap();
    let menu = SystemTrayMenu::new()
        .add_item(open)
        .add_item(restart)
        .add_item(separator)
        .add_item(quit);
    SystemTray::new().with_menu(menu)
}

pub fn handle_event(app: &AppHandle, event: SystemTrayEvent) {
    match event {
        SystemTrayEvent::LeftClick { .. } => {
            // 单击：显示主窗口
            if let Some(win) = app.get_window("main") {
                let _ = win.show();
                let _ = win.set_focus();
            }
        }
        SystemTrayEvent::MenuItemClick { id, .. } => match id.as_str() {
            "open" => {
                if let Some(win) = app.get_window("main") {
                    let _ = win.show();
                    let _ = win.set_focus();
                }
            }
            "restart" => {
                // 触发重新启动主进程：通过 invoke 派发到 commands
                if let Some(win) = app.get_window("main") {
                    let _ = win.emit("airunning://restart-core", ());
                }
            }
            "quit" => {
                log::info!("tray: quit selected");
                app.exit(0);
            }
            _ => {}
        },
        _ => {}
    }
}
