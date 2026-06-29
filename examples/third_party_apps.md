# 第三方应用接入 AIRunning

AIRunning 监听 `http://127.0.0.1:11434`，对外提供 **四套兼容协议**。

## 通用

| 协议 | base URL | 鉴权头 |
| --- | --- | --- |
| OpenAI | `http://127.0.0.1:11434/v1` | `Authorization: Bearer <任意字符串>` |
| Ollama | `http://127.0.0.1:11434` | 无 |
| Anthropic | `http://127.0.0.1:11434` | `x-api-key: <任意字符串>`、`anthropic-version: 2023-06-01` |
| Gemini | `http://127.0.0.1:11434` | 无 |

> 鉴权默认关闭（`config.yaml` 中 `server.auth.enabled: false`）；生产环境务必开启并配置强 key。

## OpenAI 协议

```python
from openai import OpenAI

client = OpenAI(
    base_url="http://127.0.0.1:11434/v1",
    api_key="not-needed",
)

resp = client.chat.completions.create(
    model="qwen2.5:7b-instruct-q4_K_M",
    messages=[{"role": "user", "content": "你好"}],
    stream=True,
)
for chunk in resp:
    print(chunk.choices[0].delta.content or "", end="")
```

## Ollama 协议

```python
import requests, json

resp = requests.post(
    "http://127.0.0.1:11434/api/chat",
    json={
        "model": "qwen2.5:7b-instruct-q4_K_M",
        "messages": [{"role": "user", "content": "你好"}],
        "stream": False,
    },
)
print(resp.json()["message"]["content"])
```

## Anthropic 协议

```python
import anthropic

client = anthropic.Anthropic(
    base_url="http://127.0.0.1:11434",
    api_key="not-needed",
)

msg = client.messages.create(
    model="qwen2.5:7b-instruct-q4_K_M",
    max_tokens=256,
    messages=[{"role": "user", "content": "你好"}],
)
print(msg.content[0].text)
```

## Gemini 协议

```python
import google.generativeai as genai

genai.configure(
    api_key="not-needed",
    transport="rest",
    client_options={"api_endpoint": "http://127.0.0.1:11434"},
)

model = genai.GenerativeModel("qwen2.5:7b-instruct-q4_K_M")
print(model.generate_content("你好").text)
```

## 已验证可用客户端（v0.2 计划）

- [ ] OpenAI Python SDK
- [ ] OpenAI Node SDK
- [ ] LangChain ChatOpenAI
- [ ] LlamaIndex
- [ ] ChatBox（桌面）
- [ ] Continue（VS Code）
- [ ] Anthropic Python SDK
- [ ] Claude 桌面客户端（改 base_url）
- [ ] Gemini Web（hosts 劫持）
- [ ] Ollama CLI / 官方客户端
