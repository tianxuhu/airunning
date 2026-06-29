# 客户端集成示例

> 如何把 AIRunning 接入到常见的 LLM 客户端 / IDE / Web UI

AIRunning 在 11434 端口暴露 OpenAI / Ollama / Anthropic / Gemini 4 套协议，
**任意兼容 OpenAI 的客户端都能直接用**，只要把 `base_url` 改成 `http://localhost:11434/v1`。

---

## 1. OpenAI Python SDK

```python
from openai import OpenAI

client = OpenAI(
    base_url="http://localhost:11434/v1",
    api_key="not-needed",  # 默认无鉴权
)

resp = client.chat.completions.create(
    model="qwen2.5:0.5b-instruct-q4_K_M",
    messages=[{"role": "user", "content": "hello"}],
    temperature=0.7,
    max_tokens=256,
)
print(resp.choices[0].message.content)
```

流式：

```python
stream = client.chat.completions.create(
    model="qwen2.5:0.5b-instruct-q4_K_M",
    messages=[{"role": "user", "content": "hello"}],
    stream=True,
)
for chunk in stream:
    delta = chunk.choices[0].delta.content or ""
    print(delta, end="", flush=True)
```

启用鉴权后：

```python
client = OpenAI(
    base_url="http://localhost:11434/v1",
    api_key="your-secret-key",  # 配置在 config.yaml server.auth.keys
)
```

---

## 2. Anthropic Python SDK

```python
from anthropic import Anthropic

client = Anthropic(
    base_url="http://localhost:11434",
    api_key="dummy",  # AIRunning 不校验
)

msg = client.messages.create(
    model="qwen2.5:0.5b-instruct-q4_K_M",
    max_tokens=256,
    messages=[{"role": "user", "content": "hello"}],
)
print(msg.content[0].text)
```

---

## 3. Continue（VS Code / JetBrains）

`~/.continue/config.json`：

```json
{
  "models": [
    {
      "title": "AIRunning Local",
      "provider": "openai",
      "model": "qwen2.5:0.5b-instruct-q4_K_M",
      "apiBase": "http://localhost:11434/v1",
      "apiKey": "not-needed"
    }
  ]
}
```

---

## 4. Cursor

`Settings → Models → Custom OpenAI API`：

- **OpenAI API Base**: `http://localhost:11434/v1`
- **OpenAI API Key**: `not-needed`
- **Model Name**: `qwen2.5:0.5b-instruct-q4_K_M`

然后在 `Cmd+L` 里直接用。

---

## 5. Claude Code（Anthropic 官方 CLI）

```bash
# 设置环境变量
export ANTHROPIC_BASE_URL=http://localhost:11434
export ANTHROPIC_API_KEY=dummy

# 启动
claude
```

---

## 6. Open WebUI（Docker）

```bash
docker run -d --name open-webui \
  -p 3000:8080 \
  -e OPENAI_API_BASE_URL=http://host.docker.internal:11434/v1 \
  -e OPENAI_API_KEY=not-needed \
  ghcr.io/open-webui/open-webui:main
```

打开 `http://localhost:3000` 即可。

> macOS / Windows 上 `host.docker.internal` 直接可用；
> Linux 上加 `--add-host=host.docker.internal:host-gateway`。

---

## 7. LangChain

```python
from langchain_openai import ChatOpenAI

llm = ChatOpenAI(
    base_url="http://localhost:11434/v1",
    api_key="not-needed",
    model="qwen2.5:0.5b-instruct-q4_K_M",
    temperature=0.7,
)

resp = llm.invoke("hello")
print(resp.content)
```

---

## 8. LlamaIndex

```python
from llama_index.llms.openai import OpenAI

llm = OpenAI(
    api_base="http://localhost:11434/v1",
    api_key="not-needed",
    model="qwen2.5:0.5b-instruct-q4_K_M",
)

resp = llm.complete("hello")
print(resp.text)
```

---

## 9. Chatbox / Cherry Studio 等桌面客户端

通用步骤：

1. 设置 → 模型服务 → 添加 OpenAI 兼容服务
2. API Base URL：`http://localhost:11434/v1`
3. API Key：`not-needed`（或你的 Bearer Token）
4. Model：`qwen2.5:0.5b-instruct-q4_K_M`

---

## 10. curl

最小可复现：

```bash
curl http://localhost:11434/v1/chat/completions \
  -H "Content-Type: application/json" \
  -d '{
    "model":"qwen2.5:0.5b-instruct-q4_K_M",
    "messages":[{"role":"user","content":"hello"}]
  }'
```

流式：

```bash
curl -N http://localhost:11434/v1/chat/completions \
  -H "Content-Type: application/json" \
  -d '{
    "model":"qwen2.5:0.5b-instruct-q4_K_M",
    "messages":[{"role":"user","content":"hello"}],
    "stream":true
  }'
```
