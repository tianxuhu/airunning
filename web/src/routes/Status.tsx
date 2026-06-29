import { useEffect, useState } from "react";
import { api, type ModelInfo, type SetupStatus } from "../api";

export default function Status() {
  const [health, setHealth] = useState<string>("checking…");
  const [models, setModels] = useState<ModelInfo[]>([]);
  const [setup, setSetup] = useState<SetupStatus | null>(null);
  const [err, setErr] = useState<string>("");

  useEffect(() => {
    (async () => {
      try {
        const h = await api.health();
        setHealth(h.status);
        const m = await api.listModels();
        setModels(m.data ?? []);
        const s = await api.setupStatus();
        setSetup(s);
      } catch (e) {
        setErr((e as Error).message);
      }
    })();
  }, []);

  return (
    <>
      <h1 className="page-title">总览</h1>
      <div className="grid">
        <div className="card">
          <h3>服务状态</h3>
          <div className="kv">
            <span className="k">健康</span>
            <span className="v">{health}</span>
          </div>
          <div className="kv">
            <span className="k">地址</span>
            <span className="v">http://127.0.0.1:11434</span>
          </div>
          <div className="kv">
            <span className="k">版本</span>
            <span className="v">{setup?.version ?? "—"}</span>
          </div>
          {err && <div className="error">{err}</div>}
        </div>

        <div className="card">
          <h3>已加载模型</h3>
          <div className="kv">
            <span className="k">数量</span>
            <span className="v">{models.length}</span>
          </div>
          <div className="kv">
            <span className="k">总大小</span>
            <span className="v">
              {(
                models.reduce((s, m) => s + (m.size_bytes || 0), 0) /
                1024 /
                1024 /
                1024
              ).toFixed(2)}{" "}
              GB
            </span>
          </div>
          {models.length === 0 && (
            <div className="muted" style={{ marginTop: 8 }}>
              还没有模型，去 <a href="#/models">模型管理</a> 拉取一个。
            </div>
          )}
        </div>

        <div className="card">
          <h3>兼容 API（v0.5）</h3>
          <div className="muted">base_url: <code>http://127.0.0.1:11434</code></div>
          <table className="protocols" style={{ marginTop: 8, width: "100%" }}>
            <thead>
              <tr>
                <th>协议</th>
                <th>端点</th>
                <th>流式</th>
                <th>tools</th>
              </tr>
            </thead>
            <tbody>
              <tr>
                <td>OpenAI</td>
                <td><code>/v1/chat/completions</code></td>
                <td>✓</td>
                <td>✓</td>
              </tr>
              <tr>
                <td>Anthropic</td>
                <td><code>/v1/messages</code></td>
                <td>✓</td>
                <td>✓</td>
              </tr>
              <tr>
                <td>Gemini</td>
                <td><code>/v1beta/models/&lt;model&gt;:generateContent</code></td>
                <td>✓</td>
                <td>✓</td>
              </tr>
              <tr>
                <td>Ollama</td>
                <td><code>/api/chat</code></td>
                <td>✓</td>
                <td>✓</td>
              </tr>
            </tbody>
          </table>
          <div className="muted" style={{ marginTop: 8, fontSize: 12 }}>
            Agent 循环：<code>POST /v1/agent/chat</code>（server 侧驱动整段 tool 循环）。
            工具清单：<code>GET /v1/tools</code>。
          </div>
        </div>

        {setup && (
          <div className="card">
            <h3>运行时</h3>
            <div className="kv">
              <span className="k">Python</span>
              <span className="v">{setup.python}</span>
            </div>
            <div className="kv">
              <span className="k">平台</span>
              <span className="v" style={{ fontSize: 12 }}>{setup.platform}</span>
            </div>
            <div className="kv">
              <span className="k">后端</span>
              <span className="v">
                {setup.default_backend}{" "}
                {setup.backend_available ? (
                  <span className="success">✓</span>
                ) : (
                  <span className="error">未安装</span>
                )}
              </span>
            </div>
            <div className="kv">
              <span className="k">模型目录</span>
              <span className="v" style={{ fontSize: 11 }}>
                <code>{setup.models_dir}</code>
              </span>
            </div>
          </div>
        )}
      </div>
    </>
  );
}
