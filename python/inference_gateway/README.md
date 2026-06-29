# inference-gateway

AIRunning 项目的 Python 推理 sidecar。对外暴露内部统一 IR 接口，由 Rust 主进程调用。

## 安装

```bash
# 推荐：开发环境
pip install -e ".[llamacpp]"

# GPU 推理
pip install -e ".[vllm]"

# 全部
pip install -e ".[all]"
```

## 启动

```bash
# 方式 1：通过 uvicorn
uvicorn inference_gateway.server:app --host 127.0.0.1 --port 11435

# 方式 2：通过 console_script
airunning-gateway
```

## 环境变量

| 变量 | 默认值 | 说明 |
| --- | --- | --- |
| `AIRUNNING_HOST` | `127.0.0.1` | 监听地址 |
| `AIRUNNING_PORT` | `11435` | 监听端口 |
| `AIRUNNING_MODELS_DIR` | `~/.airunning/models` | 模型目录 |
| `AIRUNNING_DEFAULT_BACKEND` | `llama_cpp` | 默认后端 |
| `AIRUNNING_LOG_LEVEL` | `info` | 日志级别 |

## 端点

| Method | Path | 说明 |
| --- | --- | --- |
| GET | `/healthz` | 健康检查 |
| POST | `/internal/chat` | 内部 IR 非流式对话 |
| POST | `/internal/chat/stream` | 内部 IR 流式对话（SSE） |
| POST | `/internal/embeddings` | 向量化 |
| POST | `/internal/models` | 列出本地模型 |
| POST | `/internal/models/{name}` | 模型详情 |
| POST | `/internal/pull` | 拉取模型 |
