import { useEffect, useState } from "react";
import { api, type CatalogEntry, type PullTask, type SetupStatus } from "../api";

interface Props {
  status: SetupStatus;
  onDone: () => void;
}

type Step = "welcome" | "pick-model" | "pulling" | "ready";

export default function FirstRunWizard({ status, onDone }: Props) {
  const [step, setStep] = useState<Step>("welcome");
  const [catalog, setCatalog] = useState<CatalogEntry[]>([]);
  const [selected, setSelected] = useState<string>("");
  const [task, setTask] = useState<PullTask | null>(null);
  const [err, setErr] = useState("");

  useEffect(() => {
    api.catalog().then((c) => {
      const list = c.models ?? [];
      setCatalog(list);
      if (list.length) setSelected(list[0].id);
    });
  }, []);

  // 轮询拉取进度
  useEffect(() => {
    if (!task || task.status === "completed" || task.status === "failed") return;
    const t = setInterval(async () => {
      try {
        const s = await api.pullStatus(task.task_id);
        setTask(s);
      } catch (e) {
        setErr((e as Error).message);
      }
    }, 1000);
    return () => clearInterval(t);
  }, [task]);

  async function startPull() {
    if (!selected) return;
    setErr("");
    try {
      const r = await api.pull(selected);
      setTask({
        task_id: r.task_id,
        model_id: selected,
        status: "running",
        progress: 0,
        downloaded_bytes: 0,
        total_bytes: 0,
        speed_bps: 0,
        error: null,
      });
      setStep("pulling");
    } catch (e) {
      setErr((e as Error).message);
    }
  }

  async function finish() {
    try {
      await api.completeSetup();
    } catch {
      /* ignore */
    }
    onDone();
  }

  return (
    <div className="wizard-overlay">
      <div className="wizard">
        <div className="wizard-steps">
          <div className={step === "welcome" ? "active" : ""}>① 欢迎</div>
          <div className={step === "pick-model" ? "active" : ""}>② 选择模型</div>
          <div className={step === "pulling" ? "active" : ""}>③ 下载</div>
          <div className={step === "ready" ? "active" : ""}>④ 完成</div>
        </div>

        {step === "welcome" && (
          <div className="wizard-body">
            <h2>欢迎使用 AIRunning</h2>
            <p>本地大模型运行平台 · OpenAI / Ollama / Anthropic / Gemini 四协议兼容</p>
            <div className="kv">
              <span className="k">Python</span>
              <span className="v">{status.python}</span>
            </div>
            <div className="kv">
              <span className="k">后端</span>
              <span className="v">
                {status.default_backend}{" "}
                {status.backend_available ? (
                  <span className="success">✓ 已安装</span>
                ) : (
                  <span className="error">✗ 未安装，请先 `pip install llama-cpp-python`</span>
                )}
              </span>
            </div>
            <div className="kv">
              <span className="k">模型目录</span>
              <span className="v"><code>{status.models_dir}</code></span>
            </div>
            <div className="wizard-actions">
              <button
                className="btn primary"
                onClick={() => setStep("pick-model")}
                disabled={!status.backend_available}
              >
                下一步
              </button>
            </div>
            {!status.backend_available && (
              <div className="error" style={{ marginTop: 12 }}>
                请先在终端执行：<br />
                <code>pip install -e "python/inference_gateway[llamacpp]"</code>
              </div>
            )}
          </div>
        )}

        {step === "pick-model" && (
          <div className="wizard-body">
            <h2>选择第一个模型</h2>
            <p className="muted">推荐选择小型模型作为起步，可随时在「模型」页面增删更多。</p>
            <div className="model-grid">
              {catalog.map((m) => (
                <label
                  key={m.id}
                  className={`model-option ${selected === m.id ? "selected" : ""}`}
                >
                  <input
                    type="radio"
                    name="model"
                    value={m.id}
                    checked={selected === m.id}
                    onChange={() => setSelected(m.id)}
                  />
                  <div>
                    <div className="model-id">{m.id}</div>
                    <div className="muted">
                      {m.family} · {m.params} · {m.quantization} · {(m.size_bytes / 1024 / 1024 / 1024).toFixed(2)} GB
                    </div>
                    <div className="muted" style={{ fontSize: 11 }}>License: {m.license}</div>
                  </div>
                </label>
              ))}
            </div>
            <div className="wizard-actions">
              <button className="btn" onClick={() => setStep("welcome")}>上一步</button>
              <button className="btn primary" onClick={startPull} disabled={!selected}>
                开始下载
              </button>
            </div>
            {err && <div className="error">{err}</div>}
          </div>
        )}

        {step === "pulling" && task && (
          <div className="wizard-body">
            <h2>下载中…</h2>
            <p className="muted">{task.model_id}</p>
            <div className="progress">
              <div
                className="progress-bar"
                style={{ width: `${Math.round(task.progress * 100)}%` }}
              />
            </div>
            <div className="kv">
              <span className="k">进度</span>
              <span className="v">{Math.round(task.progress * 100)}%</span>
            </div>
            <div className="kv">
              <span className="k">已下载</span>
              <span className="v">
                {(task.downloaded_bytes / 1024 / 1024).toFixed(1)} MB
                {task.total_bytes
                  ? ` / ${(task.total_bytes / 1024 / 1024).toFixed(1)} MB`
                  : ""}
              </span>
            </div>
            <div className="kv">
              <span className="k">速度</span>
              <span className="v">
                {task.speed_bps > 0
                  ? `${(task.speed_bps / 1024 / 1024).toFixed(1)} MB/s`
                  : "—"}
              </span>
            </div>
            {task.status === "completed" && (
              <div className="success" style={{ marginTop: 8 }}>
                ✓ 下载完成
              </div>
            )}
            {task.status === "failed" && (
              <div className="error" style={{ marginTop: 8 }}>
                下载失败：{task.error}
              </div>
            )}
            <div className="wizard-actions">
              {task.status === "completed" ? (
                <button className="btn primary" onClick={() => setStep("ready")}>
                  下一步
                </button>
              ) : task.status === "failed" ? (
                <button
                  className="btn"
                  onClick={() => {
                    setTask(null);
                    setStep("pick-model");
                  }}
                >
                  重试
                </button>
              ) : (
                <span className="muted">请稍候…</span>
              )}
            </div>
          </div>
        )}

        {step === "ready" && (
          <div className="wizard-body">
            <h2>准备就绪 🎉</h2>
            <p>已选择模型：<code>{task?.model_id ?? selected}</code></p>
            <p className="muted">
              提示：第三方应用可以把 base_url 改为
              <code> http://127.0.0.1:11434/v1</code> 接入。
            </p>
            <div className="wizard-actions">
              <button className="btn primary" onClick={finish}>
                进入控制台
              </button>
            </div>
          </div>
        )}
      </div>
    </div>
  );
}
