"""Transformers 后端（v0.3+ 落地，v0.2 占位）。"""

from __future__ import annotations

import asyncio
import uuid
from typing import AsyncIterator

from ..schemas import InternalChatChunk, InternalChatRequest, InternalChatResponse
from .base import BaseBackend


class TransformersBackend(BaseBackend):
    """Transformers 后端（v0.3+ 落地）。

    v0.2 阶段提供骨架实现，加载/推理抛 NotImplementedError，
    引导用户优先使用 llama_cpp 后端跑通流程。
    """

    name = "transformers"

    def __init__(self) -> None:
        self._loaded: dict[str, object] = {}

    async def load(self, model_id: str, model_path: str) -> None:  # noqa: D401
        # v0.3 实现：使用 AutoModelForCausalLM.from_pretrained(model_path)
        raise NotImplementedError(
            "transformers backend will be implemented in v0.3. "
            f"please run: `pip install '.[llamacpp]'` and use llama_cpp backend"
        )

    async def chat(self, request: InternalChatRequest) -> InternalChatResponse:
        await self.load(request.model, request.model)
        raise NotImplementedError

    async def chat_stream(
        self, request: InternalChatRequest
    ) -> AsyncIterator[InternalChatChunk]:
        await self.load(request.model, request.model)
        yield InternalChatChunk(
            id=f"chatcmpl-{uuid.uuid4().hex[:8]}",
            model=request.model,
            delta="",
            finish_reason="stop",
        )

    async def embeddings(self, model_id: str, inputs: list[str]) -> list[list[float]]:
        raise NotImplementedError

    async def unload(self, model_id: str) -> None:  # noqa: D401
        self._loaded.pop(model_id, None)
