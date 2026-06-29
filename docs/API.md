# AIRunning API 文档

> v1.0 全部端点

## 通用约定

- Base URL：`http://localhost:11434`
- 鉴权：默认关闭；启用后 `Authorization: Bearer <key>`，每把 key 带 scope
- 流式：SSE（`text/event-stream`），最后一条为 `data: [DONE]`
- 错误格式：`{"error": {"code": "...", "message": "..."}}`
- 请求 ID：所有请求都返回 `x-request-id` 头

---

## 1. 协议端点

### 1.1 OpenAI 兼容

| Method | Path | 说明 |
|---|---|---|
| `POST` | `/v1/chat/completions` | 对话（支持 stream / tools / response_format） |
| `POST` | `/v1/completions` | 文本补全（legacy） |
| `POST` | `/v1/embeddings` | Embedding |
| `GET` | `/v1/models` | 列出模型 |
| `GET` | `/v1/models/:model` | 取单个模型信息 |

#### Chat Completions 示例

```bash
curl http://localhost:11434/v1/chat/completions \
  -H "Content-Type: application/json" \
  -d '{
    "model": "qwen2.5:0.5b-instruct-q4_K_M",
    "messages": [
      {"role":"system","content":"You are a helpful assistant."},
      {"role":"user","content":"hello"}
    ],
    "temperature": 0.7,
    "max_tokens": 256,
    "stream": false
  }'
```

#### Tools 示例

```bash
curl http://localhost:11434/v1/chat/completions \
  -H "Content-Type: application/json" \
  -d '{
    "model": "qwen2.5:0.5b-instruct-q4_K_M",
    "messages": [{"role":"user","content":"what time is it?"}],
    "tools": [
      {
        "type": "function",
        "function": {
          "name": "get_current_time",
          "description": "Get current UTC time",
          "parameters": {"type":"object","properties":{}}
        }
      }
    ],
    "tool_choice": "auto"
  }'
```

#### response_format JSON Schema

```bash
curl http://localhost:11434/v1/chat/completions \
  -H "Content-Type: application/json" \
  -d '{
    "model": "qwen2.5:0.5b-instruct-q4_K_M",
    "messages": [{"role":"user","content":"return a JSON object"}],
    "response_format": {
      "type": "json_schema",
      "json_schema": {
        "name": "result",
        "schema": {
          "type": "object",
          "properties": {"answer": {"type": "string"}},
          "required": ["answer"]
        }
      }
    }
  }'
```

### 1.2 Ollama 兼容

| Method | Path | 说明 |
|---|---|---|
| `POST` | `/api/generate` | 生成 |
| `POST` | `/api/chat` | 对话 |
| `GET` | `/api/tags` | 列出模型 |
| `POST` | `/api/show` | 模型信息 |
| `GET` | `/api/ps` | 活跃模型 |
| `POST` | `/api/pull` | 拉取 |
| `GET` | `/api/pull/:id` | 拉取进度 |
| `POST` | `/api/embeddings` | Embedding |
| `POST` | `/api/delete` | 删除 |
| `POST` | `/api/create` | 创建（Modelfile） |
| `POST` | `/api/copy` | 复制 |

### 1.3 Anthropic 兼容

| Method | Path | 说明 |
|---|---|---|
| `POST` | `/v1/messages` | Claude 风格对话（stream / tools） |

```bash
curl http://localhost:11434/v1/messages \
  -H "Content-Type: application/json" \
  -H "x-api-key: dummy" \
  -H "anthropic-version: 2023-06-01" \
  -d '{
    "model": "qwen2.5:0.5b-instruct-q4_K_M",
    "max_tokens": 256,
    "messages": [{"role":"user","content":"hello"}]
  }'
```

### 1.4 Gemini 兼容

| Method | Path | 说明 |
|---|---|---|
| `POST` | `/v1beta/models/:model:generateContent` | 单次 |
| `POST` | `/v1beta/models/:model:streamGenerateContent` | 流式 |

```bash
curl "http://localhost:11434/v1beta/models/qwen2.5:0.5b-instruct-q4_K_M:generateContent" \
  -H "Content-Type: application/json" \
  -d '{
    "contents": [
      {"role":"user","parts":[{"text":"hello"}]}
    ]
  }'
```

---

## 2. Agent 端点（v0.4+）

### 2.1 `POST /v1/agent/chat`

服务端驱动 Agent 循环，一次调用拿到完整多轮结果。

```bash
curl http://localhost:11434/v1/agent/chat \
  -H "Content-Type: application/json" \
  -d '{
    "model": "qwen2.5:0.5b-instruct-q4_K_M",
    "messages": [{"role":"user","content":"what is 2+2*3?"}],
    "tools": [
      {
        "type":"function",
        "function":{
          "name":"calculator",
          "description":"evaluate math",
          "parameters":{
            "type":"object",
            "properties":{
              "expression":{"type":"string"}
            },
            "required":["expression"]
          }
        }
      }
    ],
    "max_iterations": 4
  }'
```

返回：

```json
{
  "messages": [...],
  "iterations": 2,
  "final_assistant_index": 4,
  "tool_invocations": [
    {
      "iteration": 0,
      "tool_call_id": "call_xxx",
      "name": "calculator",
      "arguments": {"expression": "2+2*3"},
      "result": {"result": 8.0, "expression": "2+2*3"},
      "elapsed_ms": 3
    }
  ],
  "termination": "completed"
}
```

### 2.2 `GET /v1/tools`

列出全部可用工具（OpenAI 风格）：

```json
{
  "tools": [
    {
      "type": "function",
      "function": {
        "name": "get_current_time",
        "description": "返回当前 UTC 时间",
        "parameters": {...}
      }
    },
    {"type": "function", "function": {"name": "calculator", ...}},
    {"type": "function", "function": {"name": "echo", ...}},
    {"type": "function", "function": {"name": "get_server_status", ...}}
  ]
}
```

### 2.3 `POST /v1/tools/execute`

直接执行一个工具（绕过 Agent 循环）。

```bash
curl http://localhost:11434/v1/tools/execute \
  -H "Content-Type: application/json" \
  -d '{
    "name": "calculator",
    "arguments": {"expression": "sqrt(144)"}
  }'
```

返回：`{"result": {"result": 12.0, "expression": "sqrt(144)"}}`

---

## 3. Setup 端点

| Method | Path | 说明 |
|---|---|---|
| `GET` | `/setup/status` | 首启检测 |
| `POST` | `/setup/complete` | 标记首启完成 |
| `GET` | `/setup/catalog` | 内置模型目录 |
| `GET` | `/setup/pull/:task_id` | 拉取任务状态 |

---

## 4. 运维端点

| Method | Path | 说明 |
|---|---|---|
| `GET` | `/healthz` | liveness（永远 200） |
| `GET` | `/readyz` | readiness（sidecar 200 / 503） |
| `GET` | `/metrics` | Prometheus 文本格式 |
| `GET` | `/` | 服务基本信息 |

`/metrics` 输出示例：

```
# HELP airunning_requests_total Total number of requests
# TYPE airunning_requests_total counter
airunning_requests_total 42
# HELP airunning_active_requests Number of currently active requests
# TYPE airunning_active_requests gauge
airunning_active_requests 1
# HELP airunning_request_duration_seconds Request duration in seconds
# TYPE airunning_request_duration_seconds histogram
airunning_request_duration_seconds_bucket{le="0.05"} 30
airunning_request_duration_seconds_bucket{le="0.1"} 38
...
```

---

## 5. 错误码

| HTTP | code | 含义 |
|---|---|---|
| 400 | `bad_request` | 请求体格式错误 |
| 401 | `unauthorized` | 缺 / 错 Bearer Token |
| 403 | `forbidden` | Token scope 不够 |
| 404 | `not_found` | 模型 / 工具不存在 |
| 422 | `tool_execution_failed` / `agent_loop_failed` | 工具 / Agent 错误 |
| 429 | `rate_limited` | 触发速率限制 |
| 500 | `internal_error` | 内部异常 |
| 502 | `upstream_error` | sidecar 上游错误 |
| 503 | `model_not_loaded` / `sidecar` 未就绪 |

---

## 6. Scope 矩阵

| Scope | 路由 |
|---|---|
| `*` 或 `admin` | 全部 |
| `read` / `models` | `GET /v1/models*`, `GET /api/tags`, `GET /api/ps` |
| `write` | `POST /v1/completions`, `/v1/embeddings`, ollama 写操作 |
| `chat` | OpenAI chat, Anthropic messages, Gemini generateContent, ollama chat/generate |
| `agent` | `/v1/agent/*`, `/v1/tools/*` |
| `setup` | `/setup/*` |

配置示例：

```yaml
server:
  auth:
    enabled: true
    keys:
      - name: "admin"
        value: "secret-admin-key"
        scopes: ["*"]
      - name: "chat-only"
        value: "secret-chat-key"
        scopes: ["chat", "read"]
      - name: "agent"
        value: "secret-agent-key"
        scopes: ["agent", "read"]
```
