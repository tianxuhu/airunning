import { useEffect, useState } from "react";
import ModelCard from "../components/ModelCard";
import { api, type CatalogEntry, type ModelInfo, type PullTask } from "../api";

export default function Models() {
  const [models, setModels] = useState<ModelInfo[]>([]);
  const [catalog, setCatalog] = useState<CatalogEntry[]>([]);
  const [tasks, setTasks] = useState<Record<string, PullTask>>({});
  const [err, setErr] = useState("");
  const [filter, setFilter] = useState("");

  async function refresh() {
    try {
      const m = await api.listModels();
      setModels(m.data ?? []);
      const c = await api.catalog();
      setCatalog(c.models ?? []);
    } catch (e) {
      setErr((e as Error).message);
    }
  }

  useEffect(() => {
    refresh();
  }, []);

  // 轮询所有 running 任务
  useEffect(() => {
    const running = Object.values(tasks).filter(
      (t) => t.status === "running" || t.status === "queued"
    );
    if (running.length === 0) return;
    const timer = setInterval(async () => {
      const updates: Record<string, PullTask> = {};
      for (const t of running) {
        try {
          const s = await api.pullStatus(t.task_id);
          updates[t.task_id] = s;
          if (s.status === "completed" || s.status === "failed") {
            refresh();
          }
        } catch {
          /* ignore */
        }
      }
      if (Object.keys(updates).length) {
        setTasks((prev) => ({ ...prev, ...updates }));
      }
    }, 1000);
    return () => clearInterval(timer);
  }, [tasks]);

  async function pull(name: string) {
    setErr("");
    try {
      const r = await api.pull(name);
      setTasks((prev) => ({
        ...prev,
        [r.task_id]: {
          task_id: r.task_id,
          model_id: name,
          status: "running",
          progress: 0,
          downloaded_bytes: 0,
          total_bytes: 0,
          speed_bps: 0,
          error: null,
        },
      }));
    } catch (e) {
      setErr((e as Error).message);
    }
  }

  async function rm(id: string) {
    if (!confirm(`确认删除模型 ${id} ?`)) return;
    try {
      await api.deleteModel(id);
      await refresh();
    } catch (e) {
      setErr((e as Error).message);
    }
  }

  const filteredCatalog = catalog.filter(
    (c) =>
      !filter ||
      c.id.toLowerCase().includes(filter.toLowerCase()) ||
      c.family.toLowerCase().includes(filter.toLowerCase())
  );

  const localIds = new Set(models.map((m) => m.id));
  const runningTasks = Object.values(tasks).filter(
    (t) => t.status === "running" || t.status === "queued"
  );

  return (
    <>
      <h1 className="page-title">模型管理</h1>

      {/* 拉取进度 */}
      {runningTasks.length > 0 && (
        <div className="card" style={{ marginBottom: 16 }}>
          <h3>下载中</h3>
          {runningTasks.map((t) => (
            <div key={t.task_id} style={{ marginBottom: 8 }}>
              <div style={{ display: "flex", justifyContent: "space-between" }}>
                <span>{t.model_id}</span>
                <span className="muted">
                  {Math.round(t.progress * 100)}% ·{" "}
                  {t.speed_bps > 0
                    ? `${(t.speed_bps / 1024 / 1024).toFixed(1)} MB/s`
                    : "—"}
                </span>
              </div>
              <div className="progress">
                <div
                  className="progress-bar"
                  style={{ width: `${Math.round(t.progress * 100)}%` }}
                />
              </div>
            </div>
          ))}
        </div>
      )}

      {/* 已加载的本地模型 */}
      <div className="card" style={{ marginBottom: 16 }}>
        <h3>本地模型（{models.length}）</h3>
        {models.length === 0 && (
          <div className="muted">暂无模型，请从下方拉取</div>
        )}
        <div className="grid">
          {models.map((m) => (
            <ModelCard key={m.id} model={m} onDelete={rm} />
          ))}
        </div>
      </div>

      {/* 目录 */}
      <div className="card">
        <h3>可用模型目录</h3>
        <div style={{ display: "flex", gap: 8, marginBottom: 12 }}>
          <input
            value={filter}
            onChange={(e) => setFilter(e.target.value)}
            placeholder="筛选：qwen / llama / deepseek …"
          />
        </div>
        <div className="model-grid">
          {filteredCatalog.map((c) => {
            const isLocal = localIds.has(c.id);
            const isPulling = Object.values(tasks).some(
              (t) => t.model_id === c.id && (t.status === "running" || t.status === "queued")
            );
            return (
              <div key={c.id} className="model-option">
                <div style={{ flex: 1 }}>
                  <div className="model-id">{c.id}</div>
                  <div className="muted">
                    {c.family} · {c.params} · {c.quantization} ·{" "}
                    {(c.size_bytes / 1024 / 1024 / 1024).toFixed(2)} GB
                  </div>
                  <div className="muted" style={{ fontSize: 11 }}>
                    License: {c.license}
                  </div>
                </div>
                <button
                  className="btn"
                  disabled={isLocal || isPulling}
                  onClick={() => pull(c.id)}
                >
                  {isLocal ? "✓ 已下载" : isPulling ? "下载中…" : "拉取"}
                </button>
              </div>
            );
          })}
        </div>
      </div>

      {err && <div className="error" style={{ marginTop: 12 }}>{err}</div>}
    </>
  );
}
