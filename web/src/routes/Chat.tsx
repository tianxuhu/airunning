import { useEffect, useRef, useState } from "react";
import {
  api,
  type ChatMessage,
  type ModelInfo,
} from "../api";
import {
  deleteSession,
  deriveTitle,
  getConfig,
  listSessions,
  newSession,
  saveSession,
  type ChatSession,
} from "../store";
import { runAgentLoop } from "../agent";
import { useTools } from "../tools";
import { ToolCallPanel, type ToolExecutionRecord } from "../components/ToolCallPanel";

/** 一条消息在 UI 层的扩展：携带本轮的 tool execution 记录。 */
interface MessageView {
  msg: ChatMessage;
  invocations?: ToolExecutionRecord[];
}

export default function Chat() {
  const [models, setModels] = useState<ModelInfo[]>([]);
  const [model, setModel] = useState<string>("");
  const [input, setInput] = useState("");
  const [view, setView] = useState<MessageView[]>([]);
  const [busy, setBusy] = useState(false);
  const [err, setErr] = useState("");
  const [sessions, setSessions] = useState<ChatSession[]>([]);
  const [currentId, setCurrentId] = useState<string>("");
  const [agentStatus, setAgentStatus] = useState<string>("");
  const abortRef = useRef<AbortController | null>(null);
  const scrollRef = useRef<HTMLDivElement | null>(null);

  const cfg = getConfig();

  // 初始化：拉模型 + 加载历史会话
  useEffect(() => {
    api.listModels().then((m) => {
      setModels(m.data ?? []);
      if (m.data?.[0]) setModel(m.data[0].id);
    });
    setSessions(listSessions());
  }, []);

  useEffect(() => {
    if (!model && cfg.defaultModel) setModel(cfg.defaultModel);
  }, [cfg.defaultModel, model]);

  useEffect(() => {
    scrollRef.current?.scrollTo({ top: 1e9, behavior: "smooth" });
  }, [view]);

  /** 将消息数组压平为 UI 视图。 */
  function viewFromMessages(messages: ChatMessage[]): MessageView[] {
    const out: MessageView[] = [];
    let i = 0;
    while (i < messages.length) {
      const m = messages[i];
      // assistant 后面跟一组 tool message → 用一行带 invocations 渲染
      if (m.role === "assistant" && m.tool_calls && m.tool_calls.length) {
        // 收集后续 tool 消息，按 tool_call_id 匹配
        const tcById = new Map<string, ToolExecutionRecord>();
        let j = i + 1;
        while (j < messages.length && messages[j].role === "tool") {
          const tm = messages[j];
          const tc = m.tool_calls.find((c) => c.id === tm.tool_call_id);
          if (tc) {
            tcById.set(tc.id, {
              toolCall: tc,
              ok: !/^"?\{?"?\s*"error"/.test(tm.content.trim()) && !/"ok"\s*:\s*false/.test(tm.content),
              result: tm.content,
              via: "local",
            });
          }
          j++;
        }
        // 按 tool_calls 顺序输出
        const invocations = m.tool_calls
          .map((tc) => tcById.get(tc.id))
          .filter((x): x is ToolExecutionRecord => Boolean(x));
        out.push({ msg: m, invocations });
        i = j;
        continue;
      }
      out.push({ msg: m });
      i++;
    }
    return out;
  }

  function persist(current: ChatMessage[], id: string, modelId: string) {
    if (!id) return;
    const existing = listSessions().find((s) => s.id === id);
    const sess: ChatSession = existing
      ? {
          ...existing,
          messages: current,
          model: modelId,
          updatedAt: Date.now(),
          title: existing.title === "新对话" ? deriveTitle(current) : existing.title,
        }
      : { ...newSession(modelId), id, messages: current, title: deriveTitle(current) };
    saveSession(sess);
    setSessions(listSessions());
  }

  async function send() {
    if (!input.trim() || !model || busy) return;
    setErr("");
    const userMsg: ChatMessage = { role: "user", content: input };
    const id = currentId || crypto.randomUUID();
    if (!currentId) setCurrentId(id);

    // 注入 system prompt（如设置）
    const head: ChatMessage[] = cfg.systemPrompt
      ? [{ role: "system", content: cfg.systemPrompt }]
      : [];

    // 当前正在显示的 messages（去除空 assistant 占位）
    const currentMsgs: ChatMessage[] = view
      .map((v) => v.msg)
      .filter((m) => m.role !== "assistant" || (m.content !== "" || (m.tool_calls && m.tool_calls.length)));

    const baseMessages: ChatMessage[] = [...head, ...currentMsgs, userMsg];
    setInput("");
    setBusy(true);
    setAgentStatus("模型思考中…");
    const ctrl = new AbortController();
    abortRef.current = ctrl;

    // 用于实时更新最后一条 assistant 消息
    const appendAssistant = (delta: string) => {
      setView((prev) => {
        const copy = [...prev];
        const last = copy[copy.length - 1];
        if (last && last.msg.role === "assistant") {
          copy[copy.length - 1] = {
            ...last,
            msg: { ...last.msg, content: last.msg.content + delta },
          };
        }
        return copy;
      });
    };

    try {
      // 第一次插入 user
      setView((prev) => [
        ...prev,
        { msg: userMsg },
        { msg: { role: "assistant", content: "" } },
      ]);

      const tools = useTools({
        disabled: cfg.disabledTools,
        enabled: cfg.enabledTools,
      });

      const result = await runAgentLoop({
        model,
        messages: baseMessages,
        tools,
        temperature: cfg.temperature,
        maxTokens: cfg.maxTokens,
        maxIterations: cfg.agentMaxIterations,
        toolMode: cfg.toolMode,
        onDelta: (delta) => appendAssistant(delta),
        onStep: (_step, iteration) => {
          setAgentStatus(`Agent 循环 #${iteration + 1}…`);
          // 用 viewFromMessages 重新渲染一遍
          setView((prev) => {
            // 取出当前 messages（合并 view）
            const msgs: ChatMessage[] = [];
            // 不包括空 assistant 占位
            for (const v of prev) {
              if (
                v.msg.role === "assistant" &&
                v.msg.content === "" &&
                (!v.msg.tool_calls || v.msg.tool_calls.length === 0)
              ) {
                continue;
              }
              msgs.push(v.msg);
              if (v.invocations) {
                for (const inv of v.invocations) {
                  msgs.push({
                    role: "tool",
                    content: inv.result,
                    tool_call_id: inv.toolCall.id,
                  });
                }
              }
            }
            return viewFromMessages(msgs);
          });
        },
        signal: ctrl.signal,
      });

      // 收尾：把最后一次 step 的内容合到 view
      setView((prev) => {
        // 同步：删掉最后那条空 assistant，重建完整 view
        const msgs: ChatMessage[] = [];
        for (const v of prev) {
          if (
            v.msg.role === "assistant" &&
            v.msg.content === "" &&
            (!v.msg.tool_calls || v.msg.tool_calls.length === 0)
          ) {
            continue;
          }
          msgs.push(v.msg);
          if (v.invocations) {
            for (const inv of v.invocations) {
              msgs.push({
                role: "tool",
                content: inv.result,
                tool_call_id: inv.toolCall.id,
              });
            }
          }
        }
        return viewFromMessages(msgs);
      });

      persist(result.messages, id, model);

      if (result.termination === "max_iterations") {
        setErr("达到最大 Agent 循环次数。");
      } else if (result.termination === "error") {
        setErr("对话出错。");
      }
      setAgentStatus("");
    } catch (e) {
      setErr((e as Error).message);
      setAgentStatus("");
    } finally {
      setBusy(false);
      abortRef.current = null;
    }
  }

  function stop() {
    abortRef.current?.abort();
    setBusy(false);
    setAgentStatus("");
  }

  function loadSession(s: ChatSession) {
    setCurrentId(s.id);
    setModel(s.model);
    setView(viewFromMessages(s.messages));
  }

  function newChat() {
    setCurrentId(crypto.randomUUID());
    setView([]);
  }

  function removeSession(id: string) {
    if (!confirm("确认删除此对话？")) return;
    deleteSession(id);
    setSessions(listSessions());
    if (currentId === id) newChat();
  }

  return (
    <div className="chat-layout">
      {/* 侧栏：会话列表 */}
      <aside className="chat-sidebar">
        <button className="btn primary" onClick={newChat} style={{ width: "100%" }}>
          + 新对话
        </button>
        <div className="sessions-list">
          {sessions.length === 0 && (
            <div className="muted" style={{ padding: 8 }}>暂无历史</div>
          )}
          {sessions.map((s) => (
            <div
              key={s.id}
              className={`session-item ${currentId === s.id ? "active" : ""}`}
              onClick={() => loadSession(s)}
            >
              <span style={{ flex: 1, overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap" }}>
                {s.title}
              </span>
              <button
                className="btn"
                style={{ padding: "0 6px", fontSize: 11 }}
                onClick={(e) => {
                  e.stopPropagation();
                  removeSession(s.id);
                }}
              >
                ✕
              </button>
            </div>
          ))}
        </div>
      </aside>

      {/* 主对话区 */}
      <div className="chat">
        <h1 className="page-title">对话</h1>

        <div style={{ display: "flex", gap: 8, alignItems: "center", flexWrap: "wrap" }}>
          <span className="muted">模型：</span>
          <select
            value={model}
            onChange={(e) => setModel(e.target.value)}
            style={{ maxWidth: 360 }}
          >
            {models.length === 0 && <option value="">（无可用模型）</option>}
            {models.map((m) => (
              <option key={m.id} value={m.id}>
                {m.id} ({(m.size_bytes / 1024 / 1024 / 1024).toFixed(1)} GB)
              </option>
            ))}
          </select>
          <span className="muted" style={{ fontSize: 11 }}>
            T={cfg.temperature} · max_tokens={cfg.maxTokens} · 循环上限={cfg.agentMaxIterations}
          </span>
        </div>

        <div className="chat-window" ref={scrollRef}>
          {view.length === 0 && (
            <div className="muted">开始对话…（工具：默认开启 calculator / get_current_time / get_server_status）</div>
          )}
          {view.map((v, i) => (
            <div key={i}>
              {v.invocations && v.invocations.length > 0 ? (
                <ToolCallPanel invocations={v.invocations} busy={false} />
              ) : null}
              {v.msg.role !== "tool" && (
                <div className={`msg ${v.msg.role}`}>
                  {v.msg.content ||
                    (v.msg.role === "assistant" && busy ? (
                      <span className="muted">{agentStatus || "…"}</span>
                    ) : (
                      ""
                    ))}
                </div>
              )}
            </div>
          ))}
          {busy && agentStatus && view[view.length - 1]?.msg.role !== "assistant" && (
            <div className="muted" style={{ fontSize: 11, alignSelf: "flex-start" }}>
              {agentStatus}
            </div>
          )}
        </div>

        <div className="chat-input">
          <textarea
            value={input}
            onChange={(e) => setInput(e.target.value)}
            placeholder="输入消息，Enter 发送，Shift+Enter 换行"
            onKeyDown={(e) => {
              if (e.key === "Enter" && !e.shiftKey) {
                e.preventDefault();
                send();
              }
            }}
          />
          {busy ? (
            <button className="btn" onClick={stop}>停止</button>
          ) : (
            <button
              className="btn primary"
              onClick={send}
              disabled={!model || !input.trim()}
            >
              发送
            </button>
          )}
        </div>
        {err && <div className="error">{err}</div>}
      </div>
    </div>
  );
}
