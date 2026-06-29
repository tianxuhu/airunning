/**
 * 与 Rust 主进程通信的客户端封装。
 * 默认指向同源 11434 端口；可通过 Settings 页面修改。
 */

const DEFAULT_BASE = "/";

export interface ModelInfo {
  id: string;
  name: string;
  size_bytes: number;
  quantization?: string;
  path: string;
  family?: string;
  modified_at?: string;
}

export interface ChatMessage {
  role: "system" | "user" | "assistant" | "tool";
  content: string;
  tool_calls?: ToolCall[];
  tool_call_id?: string;
}

export interface Tool {
  type: "function";
  function: {
    name: string;
    description?: string;
    parameters?: Record<string, unknown>;
  };
}

export interface ToolCall {
  id: string;
  type: "function";
  function: {
    name: string;
    arguments: string;
  };
}

export interface ResponseFormat {
  type: "text" | "json_object" | "json_schema";
  json_schema?: Record<string, unknown>;
}

export interface SetupStatus {
  version: string;
  python: string;
  platform: string;
  models_dir: string;
  models_count: number;
  default_backend: string;
  backend_available: boolean;
  is_first_run: boolean;
}

export interface PullTask {
  task_id: string;
  model_id: string;
  status: "queued" | "running" | "completed" | "failed";
  progress: number;
  downloaded_bytes: number;
  total_bytes: number;
  speed_bps: number;
  error: string | null;
}

export interface CatalogEntry {
  id: string;
  family: string;
  params: string;
  quantization: string;
  size_bytes: number;
  hf_repo: string;
  hf_file: string;
  license: string;
}

function getBase(): string {
  return localStorage.getItem("airunning.base") || DEFAULT_BASE;
}

async function http<T>(url: string, init?: RequestInit): Promise<T> {
  const resp = await fetch(url, {
    ...init,
    headers: { "Content-Type": "application/json", ...(init?.headers || {}) },
  });
  if (!resp.ok) {
    const text = await resp.text();
    throw new Error(`${resp.status}: ${text}`);
  }
  return resp.json() as Promise<T>;
}

export const api = {
  get base() {
    return getBase();
  },

  async listModels(): Promise<{ data: ModelInfo[] }> {
    return http(`${this.base}v1/models`);
  },

  async health(): Promise<{ status: string }> {
    return http(`${this.base}healthz`);
  },

  async chat(req: {
    model: string;
    messages: ChatMessage[];
    temperature?: number;
    top_p?: number;
    max_tokens?: number;
    stream?: boolean;
    tools?: Tool[];
    tool_choice?: string | Record<string, unknown>;
    response_format?: ResponseFormat;
  }): Promise<{
    choices: { message: ChatMessage; finish_reason: string }[];
  }> {
    return http(`${this.base}v1/chat/completions`, {
      method: "POST",
      body: JSON.stringify(req),
    });
  },

  // ----- Setup / Pull -----
  async setupStatus(): Promise<SetupStatus> {
    return http(`${this.base}setup/status`);
  },

  async completeSetup(): Promise<{ ok: boolean }> {
    return http(`${this.base}setup/complete`, {
      method: "POST",
      body: JSON.stringify({ first_run_complete: true }),
    });
  },

  async catalog(): Promise<{ models: CatalogEntry[] }> {
    return http(`${this.base}setup/catalog`);
  },

  async pull(name: string): Promise<{ task_id: string; status: string }> {
    return http(`${this.base}api/pull`, {
      method: "POST",
      body: JSON.stringify({ name, stream: false }),
    });
  },

  async pullStatus(taskId: string): Promise<PullTask> {
    return http(`${this.base}setup/pull/${taskId}`);
  },

  async deleteModel(name: string): Promise<{ status: string; deleted: string }> {
    return http(`${this.base}api/delete`, {
      method: "POST",
      body: JSON.stringify({ name }),
    });
  },

  // ----- Agent / Tools (v0.4) -----
  async listServerTools(): Promise<{ tools: Tool[] }> {
    return http(`${this.base}v1/tools`);
  },

  async executeServerTool(name: string, args: unknown): Promise<{
    name: string;
    ok: boolean;
    result: unknown;
  }> {
    return http(`${this.base}v1/tools/execute`, {
      method: "POST",
      body: JSON.stringify({ name, arguments: args ?? {} }),
    });
  },
};

/** 流式调用：逐 chunk 调用 onDelta / onToolCall；最终返回累积的 tool_calls 与 finish_reason。 */
export interface StreamCallbacks {
  onDelta: (delta: string, finishReason: string | null) => void;
  onToolCallDelta?: (tc: { index: number; id?: string; function_name?: string; arguments_delta?: string }) => void;
  onDone?: () => void;
}

export interface StreamResult {
  content: string;
  toolCalls: ToolCall[];
  finishReason: string | null;
}

export async function chatStream(
  req: {
    model: string;
    messages: ChatMessage[];
    temperature?: number;
    top_p?: number;
    max_tokens?: number;
    tools?: Tool[];
    tool_choice?: string | Record<string, unknown>;
    response_format?: ResponseFormat;
  },
  callbacks: StreamCallbacks,
  signal?: AbortSignal
): Promise<StreamResult> {
  const resp = await fetch(`${api.base}v1/chat/completions`, {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ ...req, stream: true }),
    signal,
  });
  if (!resp.ok || !resp.body) {
    throw new Error(`stream failed: ${resp.status}`);
  }
  const reader = resp.body.getReader();
  const decoder = new TextDecoder();
  let buf = "";
  // 累积
  let fullContent = "";
  const acc: { id: string; name: string; args: string }[] = [];
  let finishReason: string | null = null;
  while (true) {
    const { value, done } = await reader.read();
    if (done) break;
    buf += decoder.decode(value, { stream: true });
    let idx: number;
    while ((idx = buf.indexOf("\n\n")) !== -1) {
      const frame = buf.slice(0, idx);
      buf = buf.slice(idx + 2);
      for (const line of frame.split("\n")) {
        const data = line.replace(/^data:\s*/, "").trim();
        if (!data || data === "[DONE]") {
          if (data === "[DONE]") callbacks.onDone?.();
          continue;
        }
        try {
          const json = JSON.parse(data);
          const choice = json.choices?.[0];
          const delta = choice?.delta ?? {};
          if (delta.content) {
            fullContent += delta.content;
            callbacks.onDelta(delta.content, choice?.finish_reason ?? null);
          }
          for (const tc of delta.tool_calls ?? []) {
            const i = tc.index ?? 0;
            while (acc.length <= i) acc.push({ id: "", name: "", args: "" });
            if (tc.id) acc[i].id = tc.id;
            if (tc.function_name) acc[i].name = tc.function_name;
            if (tc.arguments_delta) acc[i].args += tc.arguments_delta;
            callbacks.onToolCallDelta?.(tc);
          }
          if (choice?.finish_reason) finishReason = choice.finish_reason;
        } catch {
          /* ignore */
        }
      }
    }
  }
  const toolCalls: ToolCall[] = acc.map((t, i) => ({
    id: t.id || `call_${i}`,
    type: "function",
    function: { name: t.name, arguments: t.args },
  }));
  return { content: fullContent, toolCalls, finishReason };
}
