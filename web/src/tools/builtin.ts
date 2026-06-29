/**
 * Web UI 内置工具（与 Rust server 端 builtin 镜像）。
 * 当 server 不在线或不需要走 server 时，client 可直接在自己侧执行。
 *
 * 工具列表：
 *  - get_current_time
 *  - calculator
 *  - echo
 *  - get_server_status
 */

import type { Tool, ToolCall } from "../api";

// ---------- executor 类型 ----------

export type ToolExecutor = (args: Record<string, unknown>) => Promise<string>;

export interface BuiltinToolDef {
  tool: Tool;
  /** 默认启用（用户在 Settings 里可关）。 */
  enabledByDefault: boolean;
  /** 客户端执行函数：返回 string（作为 tool 消息的 content 回送模型）。 */
  execute: ToolExecutor;
}

// ---------- 实现 ----------

const timeTool: BuiltinToolDef = {
  tool: {
    type: "function",
    function: {
      name: "get_current_time",
      description: "返回当前 UTC 时间（ISO 8601）与 Unix 时间戳。",
      parameters: {
        type: "object",
        properties: {
          timezone: { type: "string", description: "可选时区名" },
        },
      },
    },
  },
  enabledByDefault: true,
  execute: async () => {
    const now = new Date();
    return JSON.stringify({
      iso8601_utc: now.toISOString(),
      unix_timestamp: Math.floor(now.getTime() / 1000),
      timezone: Intl.DateTimeFormat().resolvedOptions().timeZone,
    });
  },
};

const calculatorTool: BuiltinToolDef = {
  tool: {
    type: "function",
    function: {
      name: "calculator",
      description: "对一个数学表达式求值，支持 + - * / ^ % 与常见数学函数。",
      parameters: {
        type: "object",
        properties: {
          expression: { type: "string" },
        },
        required: ["expression"],
      },
    },
  },
  enabledByDefault: true,
  /** 安全的算术求值器（递归下降）。支持的运算：+ - * / ^ % 与括号。 */
  execute: async (args) => {
    const expr = String(args.expression ?? "").trim();
    if (!expr) throw new Error("expression is required");
    return JSON.stringify({ result: safeEval(expr), expression: expr });
  },
};

const echoTool: BuiltinToolDef = {
  tool: {
    type: "function",
    function: {
      name: "echo",
      description: "把传入的 message 原样返回。常用于联调。",
      parameters: {
        type: "object",
        properties: { message: { type: "string" } },
        required: ["message"],
      },
    },
  },
  enabledByDefault: false,
  execute: async (args) =>
    JSON.stringify({ echo: String(args.message ?? "") }),
};

const statusTool: BuiltinToolDef = {
  tool: {
    type: "function",
    function: {
      name: "get_server_status",
      description: "返回 AIRunning 当前主进程的状态（健康检查）。",
      parameters: { type: "object", properties: {} },
    },
  },
  enabledByDefault: true,
  execute: async () => {
    try {
      const r = await fetch("/healthz");
      return JSON.stringify({ status: r.ok ? "ok" : "degraded" });
    } catch (e) {
      return JSON.stringify({ status: "unreachable", error: String(e) });
    }
  },
};

export const BUILTIN_TOOLS: BuiltinToolDef[] = [
  timeTool,
  calculatorTool,
  echoTool,
  statusTool,
];

// ---------- 工具表查找 ----------

const TOOL_MAP = new Map(BUILTIN_TOOLS.map((t) => [t.tool.function.name, t]));

export function getBuiltinTool(name: string): BuiltinToolDef | undefined {
  return TOOL_MAP.get(name);
}

// ---------- 简单的安全算术求值器 ----------

/** 词法分析：数字、运算符、括号。 */
function tokenize(src: string): string[] {
  const tokens: string[] = [];
  let i = 0;
  while (i < src.length) {
    const c = src[i];
    if (c === " " || c === "\t") {
      i++;
      continue;
    }
    if (/[0-9.]/.test(c)) {
      let j = i;
      while (j < src.length && /[0-9.]/.test(src[j])) j++;
      tokens.push(src.slice(i, j));
      i = j;
      continue;
    }
    if ("+-*/^%()".includes(c)) {
      tokens.push(c);
      i++;
      continue;
    }
    throw new Error(`unexpected char: ${c}`);
  }
  return tokens;
}

/** 递归下降 parser，运算符优先级：+ - (低) → * / % → ^ (高) → 一元 -。 */
class Parser {
  pos = 0;
  constructor(public tokens: string[]) {}
  peek(): string | undefined {
    return this.tokens[this.pos];
  }
  eat(t: string): boolean {
    if (this.peek() === t) {
      this.pos++;
      return true;
    }
    return false;
  }
  expect(t: string): void {
    if (!this.eat(t)) throw new Error(`expected '${t}'`);
  }
  parseExpr(): number {
    let v = this.parseTerm();
    while (this.peek() === "+" || this.peek() === "-") {
      const op = this.tokens[this.pos++];
      const r = this.parseTerm();
      v = op === "+" ? v + r : v - r;
    }
    return v;
  }
  parseTerm(): number {
    let v = this.parsePower();
    while (this.peek() === "*" || this.peek() === "/" || this.peek() === "%") {
      const op = this.tokens[this.pos++];
      const r = this.parsePower();
      if (op === "*") v = v * r;
      else if (op === "/") {
        if (r === 0) throw new Error("division by zero");
        v = v / r;
      } else v = v % r;
    }
    return v;
  }
  parsePower(): number {
    const base = this.parseUnary();
    if (this.peek() === "^") {
      this.pos++;
      const exp = this.parsePower(); // 右结合
      return Math.pow(base, exp);
    }
    return base;
  }
  parseUnary(): number {
    if (this.eat("-")) return -this.parseUnary();
    if (this.eat("+")) return this.parseUnary();
    return this.parsePrimary();
  }
  parsePrimary(): number {
    const t = this.peek();
    if (t === undefined) throw new Error("unexpected end");
    if (t === "(") {
      this.pos++;
      const v = this.parseExpr();
      this.expect(")");
      return v;
    }
    if (/^[0-9]/.test(t) || t.startsWith(".")) {
      this.pos++;
      return Number(t);
    }
    throw new Error(`unexpected token: ${t}`);
  }
}

export function safeEval(src: string): number {
  const p = new Parser(tokenize(src));
  const v = p.parseExpr();
  if (p.pos !== p.tokens.length) throw new Error("trailing tokens");
  return v;
}

// ---------- 工具结果渲染辅助 ----------

/** 尝试把 tool content 解析为 JSON，否则原样返回。 */
export function parseToolResult(content: string): unknown {
  try {
    return JSON.parse(content);
  } catch {
    return content;
  }
}

/** 工具调用是否被本地执行器支持。 */
export function canExecuteLocally(name: string): boolean {
  return TOOL_MAP.has(name);
}

/** 取出某个工具的 Tool 描述（用于注入到 tools 参数里）。 */
export function toolDefinition(name: string): Tool | undefined {
  return TOOL_MAP.get(name)?.tool;
}

/** 把 ToolCall（OpenAI 风格）的 arguments JSON 字符串解析为对象。 */
export function parseToolArgs(tc: ToolCall): Record<string, unknown> {
  try {
    return JSON.parse(tc.function.arguments);
  } catch {
    return {};
  }
}
