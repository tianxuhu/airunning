/**
 * localStorage 持久化层：用户配置、对话历史。
 */

import type { ChatMessage } from "./api";

// ---------- 通用 ----------

export function load<T>(key: string, fallback: T): T {
  try {
    const raw = localStorage.getItem(key);
    if (!raw) return fallback;
    return JSON.parse(raw) as T;
  } catch {
    return fallback;
  }
}

export function save(key: string, value: unknown): void {
  try {
    localStorage.setItem(key, JSON.stringify(value));
  } catch (e) {
    console.warn("localStorage save failed", e);
  }
}

// ---------- 用户配置 ----------

export interface UserConfig {
  baseUrl: string;          // 远端 base URL（默认 "/"）
  apiKey: string;           // 鉴权 key
  defaultModel: string;      // 默认选中模型
  temperature: number;
  maxTokens: number;
  systemPrompt: string;
  /// 启用的内置工具名（白名单）。空数组 = 全部用默认。
  enabledTools: string[];
  /// 关闭的工具名（黑名单）。优先级高于 enabledTools。
  disabledTools: string[];
  /// Agent 循环最大迭代次数（防止死循环）。
  agentMaxIterations: number;
  /// 工具执行模式：auto | local | server
  toolMode: "auto" | "local" | "server";
}

const KEY_CONFIG = "airunning.config";

const DEFAULT_CONFIG: UserConfig = {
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
};

export function getConfig(): UserConfig {
  return load(KEY_CONFIG, DEFAULT_CONFIG);
}

export function setConfig(cfg: Partial<UserConfig>): UserConfig {
  const merged = { ...getConfig(), ...cfg };
  save(KEY_CONFIG, merged);
  return merged;
}

// ---------- 对话历史 ----------

export interface ChatSession {
  id: string;
  title: string;
  model: string;
  messages: ChatMessage[];
  createdAt: number;
  updatedAt: number;
}

const KEY_SESSIONS = "airunning.sessions";

export function listSessions(): ChatSession[] {
  return load(KEY_SESSIONS, [] as ChatSession[]);
}

export function saveSession(s: ChatSession): void {
  const list = listSessions();
  const idx = list.findIndex((x) => x.id === s.id);
  if (idx >= 0) {
    list[idx] = s;
  } else {
    list.unshift(s);
  }
  // 仅保留最近 50 个会话
  save(KEY_SESSIONS, list.slice(0, 50));
}

export function getSession(id: string): ChatSession | undefined {
  return listSessions().find((s) => s.id === id);
}

export function deleteSession(id: string): void {
  save(
    KEY_SESSIONS,
    listSessions().filter((s) => s.id !== id)
  );
}

export function newSession(model: string): ChatSession {
  return {
    id: crypto.randomUUID(),
    title: "新对话",
    model,
    messages: [],
    createdAt: Date.now(),
    updatedAt: Date.now(),
  };
}

export function deriveTitle(messages: ChatMessage[]): string {
  const firstUser = messages.find((m) => m.role === "user");
  if (!firstUser?.content) return "新对话";
  const t = firstUser.content.trim().replace(/\s+/g, " ");
  return t.length > 30 ? t.slice(0, 30) + "…" : t;
}
