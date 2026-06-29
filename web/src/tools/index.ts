/**
 * 工具注册表：内置 client 工具 + 远端 server 工具的合并视图。
 *
 * - `useTools(settings)`：返回当前可用的 OpenAI `Tool` 列表
 * - `executeToolLocally(name, args)`：在 client 端运行（如 calculator）
 * - `executeToolOnServer(name, args)`：走 server `/v1/tools/execute`
 * - `executeTool(name, args, mode)`：按 mode 自动选边
 */

import type { Tool, ToolCall } from "../api";
import {
  BUILTIN_TOOLS,
  getBuiltinTool,
  parseToolArgs,
} from "./builtin";

export type ToolMode = "local" | "server" | "auto";

export interface ToolSettings {
  /** 被用户禁用的内置工具名（黑名单）。 */
  disabled?: string[];
  /** 仅使用这些工具名（白名单）。空 = 用全部。 */
  enabled?: string[];
}

export function useTools(settings: ToolSettings = {}): Tool[] {
  const { disabled = [], enabled = [] } = settings;
  return BUILTIN_TOOLS.filter((t) => {
    const name = t.tool.function.name;
    if (enabled.length && !enabled.includes(name)) return false;
    if (disabled.includes(name)) return false;
    return t.enabledByDefault || enabled.includes(name);
  }).map((t) => t.tool);
}

/** Client 端执行（仅当工具在 `BUILTIN_TOOLS` 内）。 */
export async function executeToolLocally(
  name: string,
  args: Record<string, unknown>
): Promise<string> {
  const t = getBuiltinTool(name);
  if (!t) throw new Error(`no local executor for tool: ${name}`);
  return await t.execute(args);
}

/** Server 端执行（POST /v1/tools/execute）。 */
export async function executeToolOnServer(
  name: string,
  args: Record<string, unknown>
): Promise<string> {
  const resp = await fetch("/v1/tools/execute", {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ name, arguments: args }),
  });
  if (!resp.ok) {
    throw new Error(`tool execute failed: ${resp.status} ${await resp.text()}`);
  }
  const data = (await resp.json()) as {
    ok: boolean;
    result: unknown;
  };
  return JSON.stringify(data.result ?? null);
}

/** 自动选择：内置 → 本地；否则 → server。 */
export async function executeTool(
  name: string,
  args: Record<string, unknown>,
  mode: ToolMode = "auto"
): Promise<{ ok: boolean; result: string; via: "local" | "server" }> {
  const useLocal =
    mode === "local" ||
    (mode === "auto" && getBuiltinTool(name) !== undefined);
  if (useLocal) {
    try {
      const out = await executeToolLocally(name, args);
      return { ok: true, result: out, via: "local" };
    } catch (e) {
      return { ok: false, result: String(e), via: "local" };
    }
  }
  try {
    const out = await executeToolOnServer(name, args);
    return { ok: true, result: out, via: "server" };
  } catch (e) {
    return { ok: false, result: String(e), via: "server" };
  }
}

/** 工具调用的便捷执行。 */
export async function runToolCall(
  tc: ToolCall,
  mode: ToolMode = "auto"
): Promise<{ ok: boolean; result: string; via: "local" | "server" }> {
  return executeTool(tc.function.name, parseToolArgs(tc), mode);
}
