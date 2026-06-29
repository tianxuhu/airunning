# Tauri 桌面客户端（v0.6 占位）

按照需求文档里程碑，**Tauri 桌面客户端在 v0.6 阶段交付**（第 11-12 周）。
当前 v0.2 脚手架**不包含** Tauri 源码，避免引入额外的构建依赖阻塞主线。

## 计划目录结构（v0.6 落地）

```
crates/tauri-app/
├── Cargo.toml
├── tauri.conf.json
├── build.rs
├── icons/                  # 需自行生成 32/128/256/512 PNG 与 .icns/.ico
├── src/
│   ├── main.rs             # 入口
│   ├── lib.rs              # 业务逻辑
│   ├── tray.rs             # 系统托盘菜单
│   └── commands.rs         # Tauri command（启动/停止主进程）
└── ui/                     # 共享 web/ 打包后的 dist/
```

## 推荐初始化方式

```bash
# 临时调试：自动生成 tauri-app 模板
cd crates
npm create tauri-app@latest tauri-app \
  --manager cargo \
  --template react-ts \
  --identifier com.airunning.app
```

## 关键能力（v0.6 实现）

- 启动/停止 airunning-core 子进程（`tauri-plugin-shell`）
- 系统托盘：图标、菜单（打开 / 模型管理 / 退出）
- 首次启动引导：检测 Python、检测模型目录、引导拉取默认模型
- 桌面通知：模型下载完成、错误告警
- 共享 `web/` 源码：构建时 `tauri.conf.json` 指向 `../../web/dist`

## 与主进程的关系

Tauri 客户端**不直接**承载 HTTP 服务，仅作为控制台入口：
- 调用 `airunning-core` 子进程并读取其 stdout
- 通过 HTTP 调用 `http://127.0.0.1:11434` 访问 API
- 通过 WebView 渲染 Web UI（同源代码）
