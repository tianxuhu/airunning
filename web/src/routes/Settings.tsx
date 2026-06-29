import { useState } from "react";
import { getConfig, setConfig, type UserConfig } from "../store";
import { BUILTIN_TOOLS } from "../tools/builtin";

export default function Settings() {
  const [cfg, setCfg] = useState<UserConfig>(getConfig());
  const [saved, setSaved] = useState(false);

  function save() {
    setConfig(cfg);
    setSaved(true);
    setTimeout(() => setSaved(false), 1500);
  }

  function reset() {
    const defaults: UserConfig = getConfig() // 先取一下拿到结构
      ? {
          baseUrl: "/",
          apiKey: "",
          defaultModel: "",
          temperature: 0.7,
          maxTokens: 1024,
          systemPrompt: "",
          enabledTools: [],
          disabledTools: [],
          agentMaxIterations: 6,
          toolMode: "auto",
        }
      : ({} as UserConfig);
    setCfg(defaults);
    setConfig(defaults);
    setSaved(true);
    setTimeout(() => setSaved(false), 1500);
  }

  function toggleTool(name: string) {
    setCfg((c) => {
      const disabled = c.disabledTools.includes(name)
        ? c.disabledTools.filter((n) => n !== name)
        : [...c.disabledTools, name];
      return { ...c, disabledTools: disabled };
    });
  }

  return (
    <>
      <h1 className="page-title">设置</h1>

      <div className="card" style={{ marginBottom: 16 }}>
        <h3>服务端连接</h3>
        <div className="form-row">
          <label>Base URL</label>
          <input
            value={cfg.baseUrl}
            onChange={(e) => setCfg({ ...cfg, baseUrl: e.target.value })}
            placeholder="http://127.0.0.1:11434"
          />
          <div className="muted">默认指向同源 11434；如要远程访问请填完整 URL。</div>
        </div>
        <div className="form-row">
          <label>API Key</label>
          <input
            type="password"
            value={cfg.apiKey}
            onChange={(e) => setCfg({ ...cfg, apiKey: e.target.value })}
            placeholder="如已开启鉴权则必填"
          />
        </div>
      </div>

      <div className="card" style={{ marginBottom: 16 }}>
        <h3>默认对话参数</h3>
        <div className="form-row">
          <label>默认模型</label>
          <input
            value={cfg.defaultModel}
            onChange={(e) => setCfg({ ...cfg, defaultModel: e.target.value })}
            placeholder="如：qwen2.5:7b-instruct-q4_K_M"
          />
        </div>
        <div className="form-row">
          <label>Temperature（{cfg.temperature}）</label>
          <input
            type="range"
            min={0}
            max={2}
            step={0.1}
            value={cfg.temperature}
            onChange={(e) => setCfg({ ...cfg, temperature: parseFloat(e.target.value) })}
          />
        </div>
        <div className="form-row">
          <label>Max Tokens</label>
          <input
            type="number"
            min={16}
            max={32768}
            value={cfg.maxTokens}
            onChange={(e) =>
              setCfg({ ...cfg, maxTokens: parseInt(e.target.value || "0", 10) })
            }
          />
        </div>
        <div className="form-row">
          <label>系统提示词（System Prompt）</label>
          <textarea
            value={cfg.systemPrompt}
            onChange={(e) => setCfg({ ...cfg, systemPrompt: e.target.value })}
            placeholder="例如：你是一个简洁的助手，回答用中文。"
          />
        </div>
      </div>

      <div className="card" style={{ marginBottom: 16 }}>
        <h3>工具调用（v0.4 Agent 循环）</h3>
        <div className="muted" style={{ marginBottom: 8 }}>
          启用工具后，模型在合适场景会自动调用，并把结果回填继续生成。
        </div>
        <div className="form-row">
          <label>工具执行模式</label>
          <select
            value={cfg.toolMode}
            onChange={(e) =>
              setCfg({ ...cfg, toolMode: e.target.value as UserConfig["toolMode"] })
            }
          >
            <option value="auto">auto（优先本地，回退 server）</option>
            <option value="local">local（仅本地）</option>
            <option value="server">server（仅服务端）</option>
          </select>
        </div>
        <div className="form-row">
          <label>Agent 循环上限（{cfg.agentMaxIterations}）</label>
          <input
            type="range"
            min={1}
            max={16}
            step={1}
            value={cfg.agentMaxIterations}
            onChange={(e) =>
              setCfg({ ...cfg, agentMaxIterations: parseInt(e.target.value, 10) })
            }
          />
          <div className="muted">达到上限后自动停止，避免失控死循环。</div>
        </div>
        <div className="form-row">
          <label>可用内置工具</label>
          {BUILTIN_TOOLS.map((t) => {
            const name = t.tool.function.name;
            const enabled = !cfg.disabledTools.includes(name);
            return (
              <label
                key={name}
                style={{
                  display: "flex",
                  gap: 8,
                  alignItems: "flex-start",
                  margin: "4px 0",
                  cursor: "pointer",
                }}
              >
                <input
                  type="checkbox"
                  checked={enabled}
                  onChange={() => toggleTool(name)}
                  style={{ width: "auto", marginTop: 4 }}
                />
                <span>
                  <strong>{name}</strong>
                  <span className="muted" style={{ marginLeft: 8, fontSize: 12 }}>
                    {t.tool.function.description}
                  </span>
                </span>
              </label>
            );
          })}
        </div>
      </div>

      <div className="card" style={{ marginBottom: 16 }}>
        <h3>数据</h3>
        <div className="muted">
          对话历史与上述配置均存储在浏览器 localStorage（key 前缀
          <code> airunning.*</code>），不上传到任何服务器。
        </div>
        <div style={{ marginTop: 12, display: "flex", gap: 8 }}>
          <button className="btn primary" onClick={save}>保存</button>
          <button className="btn" onClick={reset}>恢复默认</button>
          {saved && <span className="success" style={{ alignSelf: "center" }}>✓ 已保存</span>}
        </div>
      </div>

      <div className="card">
        <h3>关于</h3>
        <div className="kv">
          <span className="k">版本</span>
          <span className="v">v0.4.0</span>
        </div>
        <div className="kv">
          <span className="k">协议</span>
          <span className="v">OpenAI · Anthropic · Gemini · Ollama</span>
        </div>
        <div className="kv">
          <span className="k">Agent</span>
          <span className="v">内置工具 + 客户端循环（tool_call ↔ tool message）</span>
        </div>
        <div className="kv">
          <span className="k">主进程</span>
          <span className="v">Rust (axum) + Python (FastAPI sidecar)</span>
        </div>
      </div>
    </>
  );
}
