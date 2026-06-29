"""llama-cpp-python 后端（GGUF 模型）。

仅在安装 `.[llamacpp]` extras 时可用。
"""

from __future__ import annotations

import asyncio
import json
import os
import uuid
from pathlib import Path
from typing import AsyncIterator

from ..config import get_settings
from ..schemas import (
    InternalChatChunk,
    InternalChatRequest,
    InternalChatResponse,
    ToolCall,
    ToolCallDelta,
    ToolCallFunction,
)
from .base import BaseBackend


class LlamaCppBackend(BaseBackend):
    """通过 llama-cpp-python 加载 GGUF 模型。

    加载采用 LRU + 懒加载：第一次 chat 时再 load。
    """

    name = "llama_cpp"

    def __init__(self) -> None:
        self._models: dict[str, "Llama"] = {}  # type: ignore[name-defined]
        self._locks: dict[str, asyncio.Lock] = {}

    def _lock_for(self, model_id: str) -> asyncio.Lock:
        if model_id not in self._locks:
            self._locks[model_id] = asyncio.Lock()
        return self._locks[model_id]

    def _resolve_path(self, model_id: str) -> Path:
        """把 `qwen2.5:7b-instruct-q4_K_M` 映射到 `~/.airunning/models/qwen2.5/7b-instruct-q4_K_M.gguf`。
        简化策略：直接尝试 `models_dir / "{tag}.gguf"` 与 `models_dir / "{model_id}.gguf"`。
        """
        settings = get_settings()
        base = settings.expanded_models_dir()
        candidates = [
            base / f"{model_id}.gguf",
            base / model_id.replace(":", "/") / f"{model_id.split(':')[-1]}.gguf",
            base / f"{model_id.split(':')[0]}.gguf",
        ]
        for p in candidates:
            if p.exists():
                return p
        raise FileNotFoundError(
            f"gguf model file not found for '{model_id}'. tried: "
            + ", ".join(str(p) for p in candidates)
        )

    async def load(self, model_id: str, model_path: str) -> None:
        if model_id in self._models:
            return
        async with self._lock_for(model_id):
            if model_id in self._models:
                return
            from llama_cpp import Llama  # type: ignore

            settings = get_settings()
            loop = asyncio.get_event_loop()
            # llama-cpp 的加载是阻塞的，放到线程池
            llama = await loop.run_in_executor(
                None,
                lambda: Llama(
                    model_path=model_path,
                    n_gpu_layers=settings.gpu_layers,
                    n_ctx=settings.context_length,
                    verbose=False,
                ),
            )
            self._models[model_id] = llama

    async def chat(self, request: InternalChatRequest) -> InternalChatResponse:
        path = self._resolve_path(request.model)
        await self.load(request.model, str(path))
        llama = self._models[request.model]

        messages = [m.model_dump(exclude_none=True) for m in request.messages]
        loop = asyncio.get_event_loop()
        kwargs = _build_kwargs(request)
        result = await loop.run_in_executor(
            None,
            lambda: llama.create_chat_completion(messages, **kwargs),
        )
        choice = result["choices"][0]
        msg = choice.get("message", {})
        usage = result.get("usage", {})

        # 解析 tool_calls（llama-cpp 输出 dict 形式）
        tool_calls = _normalize_tool_calls(msg.get("tool_calls") or [])

        return InternalChatResponse(
            id=result.get("id", f"chatcmpl-{uuid.uuid4().hex[:8]}"),
            model=request.model,
            content=msg.get("content") or "",
            prompt_tokens=usage.get("prompt_tokens", 0),
            completion_tokens=usage.get("completion_tokens", 0),
            finish_reason=choice.get("finish_reason", "stop"),
            tool_calls=tool_calls,
        )

    async def chat_stream(
        self, request: InternalChatRequest
    ) -> AsyncIterator[InternalChatChunk]:
        path = self._resolve_path(request.model)
        await self.load(request.model, str(path))
        llama = self._models[request.model]

        messages = [m.model_dump(exclude_none=True) for m in request.messages]
        kwargs = _build_kwargs(request, stream=True)
        kwargs.pop("stream", None)  # 显式交给下面的 stream

        loop = asyncio.get_event_loop()
        queue: asyncio.Queue[InternalChatChunk | None] = asyncio.Queue()

        cid = f"chatcmpl-{uuid.uuid4().hex[:8]}"

        def producer() -> None:
            try:
                stream = llama.create_chat_completion(messages, stream=True, **kwargs)
                for chunk in stream:
                    delta_text = ""
                    finish: str | None = None
                    tool_deltas: list[ToolCallDelta] = []
                    if chunk.get("choices"):
                        c = chunk["choices"][0]
                        finish = c.get("finish_reason")
                        d = c.get("delta", {})
                        delta_text = d.get("content") or ""
                        # tool_calls 增量
                        for idx, tc in enumerate(d.get("tool_calls") or []):
                            fn = tc.get("function") or {}
                            tool_deltas.append(
                                ToolCallDelta(
                                    index=tc.get("index", idx),
                                    id=tc.get("id"),
                                    function_name=fn.get("name"),
                                    arguments_delta=fn.get("arguments"),
                                )
                            )
                    asyncio.run_coroutine_threadsafe(
                        queue.put(
                            InternalChatChunk(
                                id=cid,
                                model=request.model,
                                delta=delta_text,
                                finish_reason=finish,
                                tool_call_deltas=tool_deltas,
                            )
                        ),
                        loop,
                    ).result()
            finally:
                asyncio.run_coroutine_threadsafe(queue.put(None), loop).result()

        prod_task = loop.run_in_executor(None, producer)
        try:
            while True:
                item = await queue.get()
                if item is None:
                    break
                yield item
        finally:
            await prod_task

    async def embeddings(self, model_id: str, inputs: list[str]) -> list[list[float]]:
        path = self._resolve_path(model_id)
        await self.load(model_id, str(path))
        llama = self._models[model_id]
        loop = asyncio.get_event_loop()
        result = await loop.run_in_executor(None, lambda: llama.embed(inputs))
        return result

    async def unload(self, model_id: str) -> None:
        self._models.pop(model_id, None)


def _build_kwargs(request: InternalChatRequest, stream: bool = False) -> dict:
    """构造 llama-cpp create_chat_completion 的 kwargs。"""
    kwargs: dict = {"stream": stream}
    if request.temperature is not None:
        kwargs["temperature"] = request.temperature
    if request.top_p is not None:
        kwargs["top_p"] = request.top_p
    if request.top_k is not None:
        kwargs["top_k"] = request.top_k
    if request.max_tokens is not None:
        kwargs["max_tokens"] = request.max_tokens
    if request.stop:
        kwargs["stop"] = request.stop
    if request.seed is not None:
        kwargs["seed"] = request.seed
    # tools 透传
    if request.tools:
        kwargs["tools"] = [
            {
                "type": t.type,
                "function": {
                    "name": t.function.name,
                    "description": t.function.description or "",
                    "parameters": t.function.parameters or {"type": "object", "properties": {}},
                },
            }
            for t in request.tools
        ]
    if request.tool_choice is not None:
        kwargs["tool_choice"] = request.tool_choice
    # response_format：仅当 json_object / json_schema 时透传
    if request.response_format is not None and request.response_format.type != "text":
        rf: dict = {"type": request.response_format.type}
        if request.response_format.json_schema:
            rf["json_schema"] = request.response_format.json_schema
        kwargs["response_format"] = rf
    return kwargs


def _normalize_tool_calls(raw: list[dict]) -> list[ToolCall]:
    """把 llama-cpp 返回的 tool_calls dict 规整为 ToolCall 列表。"""
    out: list[ToolCall] = []
    for idx, tc in enumerate(raw):
        fn = tc.get("function") or {}
        name = fn.get("name") or ""
        args = fn.get("arguments") or ""
        if isinstance(args, dict):
            args = json.dumps(args, ensure_ascii=False)
        out.append(
            ToolCall(
                id=tc.get("id") or f"call_{uuid.uuid4().hex[:8]}",
                type="function",
                function=ToolCallFunction(name=name, arguments=str(args)),
            )
        )
    return out
