/**
 * 工具调用面板：在一个对话回合里，把 assistant 发起的 tool_calls 及其执行结果
 * 按"卡片"方式呈现。状态：running / ok / failed。
 */

import type { ToolCall } from "../api";
import { parseToolResult } from "../tools/builtin";

export interface ToolExecutionRecord {
  toolCall: ToolCall;
  ok: boolean;
  result: string;
  via: "local" | "server";
}

export function ToolCallPanel({
  invocations,
  busy,
}: {
  invocations: ToolExecutionRecord[];
  busy: boolean;
}) {
  if (!invocations.length && !busy) return null;

  return (
    <div className="msg tool">
      <div className="tool-header">🔧 工具调用</div>
      {invocations.map((inv, i) => (
        <div key={i} className="tool-row">
          <div className="tool-row-head">
            <span className="tool-name">{inv.toolCall.function.name}</span>
            <span className={`tool-badge ${inv.ok ? "ok" : "failed"}`}>
              {inv.ok ? "ok" : "failed"}
            </span>
            <span className="tool-via">{inv.via}</span>
          </div>
          <div className="tool-args">
            <code>{inv.toolCall.function.arguments || "{}"}</code>
          </div>
          <div className="tool-result">
            <span className="muted">↳ result:</span>{" "}
            <code>{prettyResult(inv.result)}</code>
          </div>
        </div>
      ))}
      {busy && invocations.length === 0 && (
        <div className="muted" style={{ fontSize: 11 }}>正在调用工具…</div>
      )}
    </div>
  );
}

function prettyResult(raw: string): string {
  const v = parseToolResult(raw);
  if (typeof v === "string") return v;
  try {
    return JSON.stringify(v, null, 2);
  } catch {
    return String(v);
  }
}
