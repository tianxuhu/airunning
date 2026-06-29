"""测试 echo 后端：非流 / 流 / tool_call / token 计数。"""
from __future__ import annotations

import pytest

from inference_gateway.backends.echo import EchoBackend
from inference_gateway.schemas import InternalChatRequest, InternalMessage, ResponseFormat


def _req(content: str = "hello", **kw) -> InternalChatRequest:
    return InternalChatRequest(
        model="echo",
        messages=[InternalMessage(role="user", content=content)],
        **kw,
    )


@pytest.mark.asyncio
async def test_non_stream_basic():
    be = EchoBackend()
    out = await be.chat(_req("hello"))
    assert out.content
    assert out.prompt_tokens >= 1
    assert out.completion_tokens >= 1
    assert out.finish_reason == "stop"


@pytest.mark.asyncio
async def test_stream_emits_done():
    be = EchoBackend()
    chunks = []
    async for ch in be.chat_stream(_req("hello")):
        chunks.append(ch)
    # 至少一块
    assert len(chunks) >= 1
    # 最后一块 finish_reason 非空
    assert chunks[-1].finish_reason


@pytest.mark.asyncio
async def test_response_format_json_object():
    be = EchoBackend()
    out = await be.chat(
        _req("hi", response_format=ResponseFormat(type="json_object"))
    )
    import json
    parsed = json.loads(out.content)
    assert parsed["echo"] == "hi"
    assert parsed["model"] == "echo"


@pytest.mark.asyncio
async def test_tool_message_passed_through():
    """tool role 消息应该走'总结工具结果'分支。"""
    be = EchoBackend()
    req = InternalChatRequest(
        model="echo",
        messages=[
            InternalMessage(role="user", content="what is the time?"),
            InternalMessage(
                role="tool",
                content='{"iso8601_utc":"2026-01-01T00:00:00Z","unix_timestamp":0}',
                tool_call_id="call_1",
            ),
        ],
    )
    out = await be.chat(req)
    assert "echo" in out.content.lower() or "iso" in out.content.lower()


@pytest.mark.asyncio
async def test_embeddings_returns_vectors():
    be = EchoBackend()
    vecs = await be.embeddings("echo", ["a", "b"])
    assert len(vecs) == 2
    assert all(len(v) == 8 for v in vecs)
