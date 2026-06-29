# AIRunning v1.0 发布说明

## 🎉 1.0 正式版发布

AIRunning v1.0 标志着项目进入生产可用阶段：经过 0.1 → 0.9 五个迭代周期的功能沉淀，
v1.0 在**安全、可观测、性能、可用性**四个维度全面达标。

## 安装

### 一键脚本

| 平台 | 命令 |
|---|---|
| Windows (PowerShell) | `irm https://airunning.dev/install.ps1 \| iex` |
| macOS / Linux | `curl -fsSL https://airunning.dev/install.sh \| bash` |

### Homebrew / Scoop

```bash
# macOS
brew install airunning/tap/airunning

# Windows
scoop install airunning
```

### 手动安装

1. 下载 [Release](https://github.com/airunning/airunning/releases) 对应平台的归档
2. 解压到 `/usr/local/bin`（macOS/Linux）或 `C:\Program Files\airunning`（Windows）
3. 把 `air`（CLI）和 `airunning`（daemon）加入 `PATH`

## 快速开始

```bash
# 1. 启动 daemon
air serve

# 2. 拉一个模型
air pull qwen2.5:0.5b-instruct-q4_K_M

# 3. 问一个问题
air chat "Hello, who are you?"

# 4. 或者用 curl（任何 OpenAI 客户端都可以）
curl http://localhost:11434/v1/chat/completions \
  -H "Content-Type: application/json" \
  -d '{
    "model": "qwen2.5:0.5b-instruct-q4_K_M",
    "messages": [{"role":"user","content":"hello"}]
  }'
```

## v1.0 关键能力

| 能力 | 状态 | 说明 |
|---|---|---|
| 4 大协议兼容 | ✅ | OpenAI / Ollama / Anthropic / Gemini 全部到位 |
| Bearer Token + Scope 鉴权 | ✅ | admin / read / write / chat / agent / models / setup |
| 速率限制（per-IP + per-token） | ✅ | 令牌桶算法，自动 GC |
| CORS 白名单 | ✅ | 配置化 |
| 结构化 JSON 日志 | ✅ | `AIRUNNING_LOG_FORMAT=json` 切换 |
| Prometheus 指标 | ✅ | `GET /metrics` |
| 健康探针 | ✅ | `/healthz` (liveness) + `/readyz` (readiness) |
| 请求 ID | ✅ | 自动生成/继承，贯穿日志 |
| Agent 循环（服务端 + 客户端） | ✅ | 4 个内置工具，可扩展 |
| 模型预热 | ✅ | 启动时按 `prewarm_models` 列表加载 |
| Prompt LRU 缓存 | ✅ | SHA-256 key，可配置容量 |
| 自动重试 + 熔断 | ✅ | 指数退避 + 三态熔断 |
| Tauri 桌面端 | ✅ | 系统托盘 + GPU 检测 + 进程管理 |
| 完整 CLI | ✅ | serve / stop / restart / pull / chat / doctor 等 14 个子命令 |
| 安装 / 卸载脚本 | ✅ | Windows / macOS / Linux |
| Python pytest | ✅ | 22 用例全过 |
| 跨平台负载测试 | ✅ | `load_test.py` + `load_test.sh` |
| 客户端集成示例 | ✅ | Claude Code / Cursor / Continue / Open WebUI |

## 已知限制

- **并发模型数**：`max_concurrent_per_model=4` 是默认值；多模型同时跑需要大内存
- **GGUF 量化**：`Q4_K_M` 起步；`Q8_0` / `F16` 也支持；超过 32B 建议直接用 `vllm` 后端
- **macOS 端到端**：`llama-cpp-python` 在 Apple Silicon 上仍以 Metal 加速；纯 CPU 跑 7B 较慢
- **Windows ARM64**：当前未在 CI 验证，欢迎 issue 反馈

## 升级路径

从 0.5 升级到 1.0：
- 配置文件：补 `server.rate_limit` 段（已有默认值）
- Python 侧车：从 0.5 → 0.9 升级：`uv pip install --upgrade airunning-inference-gateway`
- Web UI：完全向后兼容，无需改动

## License

MIT
