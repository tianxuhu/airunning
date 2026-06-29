# AIRunning 用户手册

> 面向使用 AIRunning 运行本地大模型的最终用户

## 目录

1. [安装](#1-安装)
2. [启动 / 停止](#2-启动--停止)
3. [拉取模型](#3-拉取模型)
4. [CLI 速查](#4-cli-速查)
5. [API 调用](#5-api-调用)
6. [桌面端（Tauri）](#6-桌面端tauri)
7. [Web 控制台](#7-web-控制台)
8. [常见问题](#8-常见问题)

---

## 1. 安装

### Windows

```powershell
# 管理员权限 PowerShell
irm https://airunning.dev/install.ps1 | iex
```

### macOS / Linux

```bash
curl -fsSL https://airunning.dev/install.sh | bash
```

脚本会自动：

- 检测 uv / Python
- 创建 `~/.airunning/` 工作目录
- 安装 `airunning`（daemon）和 `air`（CLI）
- 注册系统服务（systemd / launchd / Windows Service）

---

## 2. 启动 / 停止

### 手动

```bash
# 前台跑（看日志）
air serve

# 后台跑
air serve --detach

# 查看状态
air status

# 看日志
air logs --tail 100 -f

# 停止
air stop
```

### 系统服务

```bash
# Linux
systemctl --user start airunning
systemctl --user status airunning

# macOS
launchctl start com.airunning.daemon

# Windows
Start-Service airunning
```

---

## 3. 拉取模型

```bash
# 拉内置 catalog 中的模型
air pull qwen2.5:0.5b-instruct-q4_K_M

# 看本地模型
air ls

# 看正在跑的模型
air ps

# 删除
air rm qwen2.5:0.5b-instruct-q4_K_M
```

模型默认存放在 `~/.airunning/models/`。

---

## 4. CLI 速查

| 命令 | 用途 |
|---|---|
| `air serve` | 启动 daemon |
| `air stop` | 停止 |
| `air restart` | 重启 |
| `air status` | 状态 |
| `air logs` | 日志 |
| `air pull <model>` | 拉模型 |
| `air ls` | 列出本地模型 |
| `air ps` | 列出已加载模型 |
| `air rm <model>` | 删除模型 |
| `air run <model>` | 直接跑一次推理 |
| `air chat [model]` | 交互式对话 |
| `air agent` | Agent 循环演示 |
| `air tools` | 列出可用工具 |
| `air doctor` | 体检（环境、依赖、GPU） |
| `air config` | 打开配置文件 |
| `air version` | 版本信息 |

---

## 5. API 调用

详见 [API.md](./API.md)。所有兼容 OpenAI 的客户端都能用：

```python
from openai import OpenAI

client = OpenAI(
    base_url="http://localhost:11434/v1",
    api_key="not-needed",  # 默认无鉴权；生产环境配置 Bearer Token
)

resp = client.chat.completions.create(
    model="qwen2.5:0.5b-instruct-q4_K_M",
    messages=[{"role": "user", "content": "hello"}],
)
print(resp.choices[0].message.content)
```

---

## 6. 桌面端（Tauri）

```bash
# 启动桌面端
airunning-desktop
```

特性：

- 任务栏图标 + 托盘菜单
- 一键启动 / 停止 / 重启 daemon
- 显示 GPU 信息（CUDA / Metal / Vulkan）
- 内嵌 Web 控制台
- macOS / Windows / Linux 全平台

---

## 7. Web 控制台

```bash
air serve
# 浏览器打开 http://localhost:11434/web
```

特性：

- 模型管理（拉取 / 删除 / 进度）
- 实时对话（流式渲染）
- Agent 循环可视化
- 工具调用面板
- 系统监控（CPU / 内存 / 活跃请求）

---

## 8. 常见问题

### 8.1 启动后立即崩溃

查看 `air logs`；常见原因：

- 端口被占用：编辑 `config.yaml` 改 `server.port`
- Python 找不到：设置 `sidecar.python_path` 指向具体路径
- 模型目录无写权限：检查 `storage.models_dir`

### 8.2 模型加载慢

- 把 `runtime.gpu_layers` 调到 `-1`（全部 GPU）
- 启动时配置 `runtime.prewarm_models` 预热常用模型
- 启用 `cache.cache_capacity_bytes` 缓存相同 prompt

### 8.3 客户端连接报错

- 检查 `air status` 确认 daemon 在跑
- 浏览器端确认 CORS 白名单包含 `http://localhost:5173`
- 鉴权模式下确认 `Authorization: Bearer <key>` 正确

### 8.4 GPU 不识别

```bash
air doctor
```

会输出每个后端的检测结果。常见修复：

- NVIDIA：升级驱动到 535+；`nvidia-smi` 能跑即可
- Apple Metal：仅支持 macOS 12+
- Vulkan：装显卡驱动 + `vulkaninfo` 可用
