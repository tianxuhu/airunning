"""Echo 后端：用于无模型的开发联调。

支持 tools / response_format 的模拟：检测到特定关键字时返回假工具调用或 JSON。
"""

from __future__ import annotations

import asyncio
import json
import re
import uuid
from typing import AsyncIterator

from ..schemas import (
    InternalChatChunk,
    InternalChatRequest,
    InternalChatResponse,
    ToolCall,
    ToolCallDelta,
    ToolCallFunction,
)
from .base import BaseBackend


class EchoBackend(BaseBackend):
    """回显后端：把用户消息简单拼接后返回。用于在没有真实模型时打通端到端流程。"""

    name = "echo"

    async def load(self, model_id: str, model_path: str) -> None:  # noqa: D401
        return None

    async def chat(self, request: InternalChatRequest) -> InternalChatResponse:
        await asyncio.sleep(0)
        last_user = _last_user_text(request)
        last_tool = _last_tool_text(request)
        tool_calls = _maybe_simulate_tool_call(request, last_user)

        # 收到 tool 角色消息 → 输出基于工具结果的"最终回答"
        if last_tool is not None and not tool_calls:
            content = _summarize_tool_result(request, last_tool)
            return InternalChatResponse(
                id=f"chatcmpl-{uuid.uuid4().hex[:8]}",
                model=request.model,
                content=content,
                prompt_tokens=_approx_tokens(last_user),
                completion_tokens=_approx_tokens(content) or 1,
                finish_reason="stop",
                tool_calls=[],
            )

        if tool_calls and request.response_format is None:
            # 工具调用场景：content 为空
            content = ""
        else:
            content = _format_content(request, last_user, tool_calls)
        return InternalChatResponse(
            id=f"chatcmpl-{uuid.uuid4().hex[:8]}",
            model=request.model,
            content=content,
            prompt_tokens=_approx_tokens(last_user),
            completion_tokens=_approx_tokens(content) or 1,
            finish_reason="stop",
            tool_calls=tool_calls,
        )

    async def chat_stream(
        self, request: InternalChatRequest
    ) -> AsyncIterator[InternalChatChunk]:
        last_user = _last_user_text(request)
        last_tool = _last_tool_text(request)
        tool_calls = _maybe_simulate_tool_call(request, last_user)

        cid = f"chatcmpl-{uuid.uuid4().hex[:8]}"
        p_tokens = _approx_tokens(last_user)

        # 收到 tool 角色消息 → 输出基于工具结果的最终回答（不再发起 tool_call）
        if last_tool is not None and not tool_calls:
            content = _summarize_tool_result(request, last_tool)
            c_tokens = _approx_tokens(content) or 1
            for i, ch in enumerate(content):
                await asyncio.sleep(0.01)
                last = i == len(content) - 1
                yield InternalChatChunk(
                    id=cid,
                    model=request.model,
                    delta=ch,
                    finish_reason="stop" if last else None,
                    prompt_tokens=p_tokens if last else 0,
                    completion_tokens=c_tokens if last else 0,
                )
            return

        if tool_calls and request.response_format is None:
            content = ""
        else:
            content = _format_content(request, last_user, tool_calls)
        c_tokens = _approx_tokens(content) or 1 if content else 1

        # 1) 先流式发出 tool_calls 增量
        for tc in tool_calls:
            yield InternalChatChunk(
                id=cid,
                model=request.model,
                delta="",
                finish_reason=None,
                tool_call_deltas=[
                    ToolCallDelta(
                        index=0,
                        id=tc.id,
                        function_name=tc.function.name,
                    )
                ],
            )
            yield InternalChatChunk(
                id=cid,
                model=request.model,
                delta="",
                finish_reason=None,
                tool_call_deltas=[
                    ToolCallDelta(
                        index=0,
                        arguments_delta=tc.function.arguments,
                    )
                ],
            )

        # 2) 再流式发出 content
        for i, ch in enumerate(content):
            await asyncio.sleep(0.01)
            last = i == len(content) - 1
            yield InternalChatChunk(
                id=cid,
                model=request.model,
                delta=ch,
                finish_reason="stop" if last else "tool_use" if tool_calls else None,
                prompt_tokens=p_tokens if last else 0,
                completion_tokens=c_tokens if last else 0,
            )

        # 3) 若纯工具调用（无 content），发一个收尾 chunk
        if tool_calls and not content:
            yield InternalChatChunk(
                id=cid,
                model=request.model,
                delta="",
                finish_reason="tool_use",
                prompt_tokens=p_tokens,
                completion_tokens=c_tokens,
            )

    async def embeddings(self, model_id: str, inputs: list[str]) -> list[list[float]]:
        return [[float((hash(s + str(i)) % 100)) / 100.0 for i in range(8)] for s in inputs]

    async def unload(self, model_id: str) -> None:  # noqa: D401
        return None


def _last_user_text(request: InternalChatRequest) -> str:
    return next(
        (m.content for m in reversed(request.messages) if m.role == "user"),
        "",
    )


def _last_tool_text(request: InternalChatRequest) -> str | None:
    """返回最近一条 tool 角色消息的 content；没有则 None。"""
    for m in reversed(request.messages):
        if m.role == "tool":
            return m.content
    return None


def _summarize_tool_result(request: InternalChatRequest, tool_content: str) -> str:
    """把 tool 结果简要复述给用户。"""
    last_user = _last_user_text(request)
    if not tool_content:
        return f"[echo] 已收到工具结果（空）。你的问题：{last_user}"
    return f"[echo] 已收到工具结果：{tool_content}"


def _format_content(
    request: InternalChatRequest,
    last_user: str,
    tool_calls: list[ToolCall],
) -> str:
    if request.response_format and request.response_format.type == "json_object":
        return json.dumps(
            {"echo": last_user, "model": request.model, "tool_calls": len(tool_calls)},
            ensure_ascii=False,
        )
    if tool_calls:
        return f"[echo] would call tool {tool_calls[0].function.name}({tool_calls[0].function.arguments})"
    return f"[echo] {last_user}"


# 简单的关键字触发：消息中包含 "@" + 工具名前缀 则返回对应工具调用
_TOOL_TRIGGER = re.compile(r"@(\w+)(?:\s+(.*))?")


def _maybe_simulate_tool_call(request: InternalChatRequest, last_user: str) -> list[ToolCall]:
    if not request.tools:
        return []
    m = _TOOL_TRIGGER.search(last_user)
    if not m:
        return []
    requested_name = m.group(1)
    args_text = m.group(2) or ""
    for t in request.tools:
        if t.function.name == requested_name or requested_name in t.function.name:
            return [
                ToolCall(
                    id=f"call_{uuid.uuid4().hex[:8]}",
                    type="function",
                    function=ToolCallFunction(
                        name=t.function.name,
                        arguments=json.dumps({"raw": args_text}, ensure_ascii=False),
                    ),
                )
            ]
    return []


def _approx_tokens(s: str) -> int:
    if not s:
        return 0
    return max(1, len(s) // 4)
