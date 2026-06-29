import type { ModelInfo } from "../api";

interface Props {
  model: ModelInfo;
  onDelete?: (id: string) => void;
}

function formatSize(b: number): string {
  if (b < 1024) return `${b} B`;
  if (b < 1024 * 1024) return `${(b / 1024).toFixed(1)} KB`;
  if (b < 1024 * 1024 * 1024) return `${(b / 1024 / 1024).toFixed(1)} MB`;
  return `${(b / 1024 / 1024 / 1024).toFixed(2)} GB`;
}

function formatDate(iso?: string): string {
  if (!iso) return "—";
  try {
    return new Date(iso).toLocaleString();
  } catch {
    return iso;
  }
}

export default function ModelCard({ model, onDelete }: Props) {
  return (
    <div className="model-card">
      <div className="model-card-head">
        <div>
          <div className="model-card-name">{model.name}</div>
          <div className="muted" style={{ fontSize: 11 }}>{model.id}</div>
        </div>
        {onDelete && (
          <button
            className="btn"
            onClick={() => onDelete(model.id)}
            title="删除"
          >
            ✕
          </button>
        )}
      </div>
      <div className="model-card-stats">
        <div>
          <div className="muted" style={{ fontSize: 11 }}>大小</div>
          <div>{formatSize(model.size_bytes)}</div>
        </div>
        <div>
          <div className="muted" style={{ fontSize: 11 }}>家族</div>
          <div>{model.family ?? "—"}</div>
        </div>
        <div>
          <div className="muted" style={{ fontSize: 11 }}>量化</div>
          <div>{model.quantization ?? "—"}</div>
        </div>
      </div>
      <div className="muted" style={{ fontSize: 11, marginTop: 8 }}>
        <code>{model.path}</code>
      </div>
      <div className="muted" style={{ fontSize: 11 }}>
        更新于 {formatDate(model.modified_at)}
      </div>
    </div>
  );
}
