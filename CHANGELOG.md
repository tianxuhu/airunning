# CHANGELOG

## v1.0.0 (2026-06-29)

### 🎉 首个 GA 版

#### 安全 / 鉴权
- **Scope 鉴权**：每把 API Key 可独立配置 `scopes`（admin / read / write / chat / agent / models / setup）
- **速率限制**：双维度令牌桶（per-IP + per-token），可配置容量/补充速率
- **CORS 白名单**：基于 `server.cors` 配置，仅白名单 origin 放行
- **审计日志**：所有鉴权/授权事件都打结构化日志
- **请求 ID**：自动生成 / 继承 `x-request-id`，贯穿日志

#### 可观测性
- **结构化 JSON 日志**：`AIRUNNING_LOG_FORMAT=json` 切换
- **Prometheus 指标**：`/metrics` 端点（请求数 / 活跃数 / 耗时直方图 / token 数）
- **健康探针拆分**：`/healthz` (liveness) + `/readyz` (readiness)
- **可观测的 sidecar 通信**：所有 IPC 错误都打日志

#### 性能 / 弹性
- **模型预热**：启动时按 `runtime.prewarm_models` 列表预加载
- **Prompt LRU 缓存**：SHA-256 精确匹配，可配置容量
- **自动重试**：指数退避 + 抖动，仅对 transient 错误生效
- **熔断器**：三态（Closed/Open/HalfOpen），防雪崩

#### 测试 / 验证
- **Python pytest 套件**：22 个用例覆盖 schemas / pool / echo / server
- **Rust 单元测试**：auth scope、ratelimit token bucket、circuit breaker、cache LRU
- **跨平台负载测试**：`scripts/load_test.py`（Windows / macOS / Linux）+ `scripts/load_test.sh`
- **Web UI 构建验证**：Vite production build

#### 文档
- 用户手册 `docs/USER_MANUAL.md`
- API 文档 `docs/API.md`
- 客户端集成示例 `docs/CLIENT_INTEGRATION.md`（10 个常见客户端）
- 发布说明 `docs/RELEASE_v1.0.md`

#### 打包
- 跨平台打包脚本：`scripts/package_msi.ps1` / `scripts/package_dmg.sh` / `scripts/package_appimage.sh` / `scripts/package_deb.sh`

---

## v0.9.0 (2026-06-29)

### 性能 / 弹性
- Prompt LRU 缓存（SHA-256 key，token 容量控制）
- 自动重试 + 三态熔断器
- 模型预热（启动时按列表预加载）

### 集成测试
- Python pytest 22 用例
- 跨平台负载脚本

---

## v0.8.0 (2026-06-29)

### 安全 / 可观测
- Bearer Token + scope 鉴权
- 速率限制（per-IP / per-token 令牌桶）
- CORS 白名单
- JSON 结构化日志
- 请求 ID
- Prometheus `/metrics`
- 健康探针拆分

---

## v0.7.0 (2026-06-29)

### CLI / 服务生命周期
- 完整 CLI：14 个子命令
- 后台运行 / 优雅停止
- PID 文件管理
- systemd / launchd / Windows Service 注册

---

## v0.6.0 (2026-06-29)

### 桌面端 / 打包
- Tauri 2 桌面壳（系统托盘 + GPU 检测 + 进程管理）
- 跨平台安装脚本（Windows / macOS / Linux）
- 占位图标生成器

---

## v0.5.0 (2026-06-29)

### 协议补全
- Anthropic Messages API（stream / tools）
- Gemini generateContent + streamGenerateContent（functionCall）
- 流式 usage 字段（最后一个 chunk）

---

## v0.4.0 (2026-06-29)

### Agent 循环
- 服务端 Agent 循环 + 4 个内置工具
- 客户端 Agent 循环 + 工具调用面板
- Web UI 集成

---

## v0.3.0 (2026-06-29)

### OpenAI 协议 + 首启向导
- OpenAI tools / tool_choice / response_format 全量
- Embeddings 端点
- 首启向导
- 模型管理（拉取 / 删除 / 进度）
- Chat 持久化（localStorage）
- HF Hub 拉取

---

## v0.2.0 (2026-06-29)

### 脚手架
- Rust 核心（axum + 协议适配）
- Python sidecar（FastAPI + llama-cpp / vllm / transformers）
- Web UI（Vite + React + TypeScript）
- Tauri 占位
- CLI 雏形

---

## v0.1.0 (2026-06-29)

### 需求文档
- 13 章产品需求
