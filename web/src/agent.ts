/**
 * Agent 循环辅助函数：在 client 端驱动"调用模型 → 解析 tool_calls → 执行 → 回填"循环。
 */

import { chatStream, type ChatMessage, type StreamResult, type Tool, type ToolCall } from "./api";
import { runToolCall } from "./tools";
import { parseToolArgs } from "./tools/builtin";

export interface AgentStep {
  /** assistant 消息（可能带 tool_calls）。 */
  assistant: ChatMessage;
  /** 该轮的工具调用（空数组 = 模型未发起调用 → 已收尾）。 */
  toolCalls: ToolCall[];
  /** 每个工具的执行结果（含失败）。顺序与 toolCalls 一一对应。 */
  toolResults: { ok: boolean; result: string; via: "local" | "server" }[];
}

export interface AgentLoopOptions {
  model: string;
  messages: ChatMessage[];
  tools?: Tool[];
  temperature?: number;
  maxTokens?: number;
  toolChoice?: string | Record<string, unknown>;
  maxIterations: number;
  toolMode: "auto" | "local" | "server";
  onStep?: (step: AgentStep, iteration: number) => void;
  onDelta?: (delta: string, finishReason: string | null) => void;
  onToolCallDelta?: (tc: { index: number; id?: string; function_name?: string; arguments_delta?: string }) => void;
  signal?: AbortSignal;
}

export interface AgentLoopResult {
  /** 完整对话历史（含 system / user / assistant / tool）。 */
  messages: ChatMessage[];
  /** 全部 steps（最后一次 step 可能没有 tool_calls，表示结束）。 */
  steps: AgentStep[];
  /** 终止原因。 */
  termination: "completed" | "max_iterations" | "aborted" | "error";
  /** 最终的 assistant 文本（无 tool_calls 那次的内容）。 */
  finalContent: string;
  /** 循环总耗时（毫秒）。 */
  totalMs: number;
}

/**
 * 跑完整段 Agent 循环。返回最终 messages 数组（可直接落库或继续发送）。
 * 内部使用流式 chat 调用，因此 onDelta 会被多次调用。
 */
export async function runAgentLoop(opts: AgentLoopOptions): Promise<AgentLoopResult> {
  const started = performance.now();
  const messages: ChatMessage[] = [...opts.messages];
  const steps: AgentStep[] = [];
  let finalContent = "";
  let termination: AgentLoopResult["termination"] = "completed";

  try {
    for (let i = 0; i < opts.maxIterations; i++) {
      if (opts.signal?.aborted) {
        termination = "aborted";
        break;
      }
      const res: StreamResult = await chatStream(
        {
          model: opts.model,
          messages,
          temperature: opts.temperature,
          max_tokens: opts.maxTokens,
          tools: opts.tools,
          tool_choice: opts.toolChoice,
        },
        {
          onDelta: opts.onDelta ?? (() => {}),
          onToolCallDelta: opts.onToolCallDelta,
        },
        opts.signal
      );

      const assistantMsg: ChatMessage = {
        role: "assistant",
        content: res.content,
        ...(res.toolCalls.length ? { tool_calls: res.toolCalls } : {}),
      };
      messages.push(assistantMsg);

      // 没有 tool_calls → 模型已给出最终答案
      if (res.toolCalls.length === 0) {
        finalContent = res.content;
        steps.push({
          assistant: assistantMsg,
          toolCalls: [],
          toolResults: [],
        });
        termination = "completed";
        break;
      }

      // 执行工具
      const toolResults: AgentStep["toolResults"] = [];
      for (const tc of res.toolCalls) {
        const r = await runToolCall(tc, opts.toolMode);
        toolResults.push(r);
        messages.push({
          role: "tool",
          content: r.result,
          tool_call_id: tc.id,
        });
      }

      steps.push({
        assistant: assistantMsg,
        toolCalls: res.toolCalls,
        toolResults,
      });
      opts.onStep?.(steps[steps.length - 1], i);
    }

    if (termination === "completed" && steps[steps.length - 1]?.toolCalls.length) {
      // 走完了 maxIterations 仍未结束
      termination = "max_iterations";
    }
  } catch (e) {
    if ((e as Error).name === "AbortError") {
      termination = "aborted";
    } else {
      termination = "error";
    }
    throw e;
  } finally {
    // no-op
  }

  return {
    messages,
    steps,
    termination,
    finalContent,
    totalMs: performance.now() - started,
  };
}

// 兼容旧名（避免破坏已 import 的 Chat 组件）
export const parseToolArguments = parseToolArgs;
