"""后端抽象。"""

from __future__ import annotations

from abc import ABC, abstractmethod
from typing import AsyncIterator

from ..schemas import InternalChatChunk, InternalChatRequest, InternalChatResponse


class BaseBackend(ABC):
    """推理后端抽象基类。"""

    name: str = "base"

    @abstractmethod
    async def load(self, model_id: str, model_path: str) -> None:
        """加载模型到内存。"""

    @abstractmethod
    async def chat(self, request: InternalChatRequest) -> InternalChatResponse:
        """非流式对话。"""

    @abstractmethod
    async def chat_stream(
        self, request: InternalChatRequest
    ) -> AsyncIterator[InternalChatChunk]:
        """流式对话。"""

    @abstractmethod
    async def embeddings(self, model_id: str, inputs: list[str]) -> list[list[float]]:
        """向量化。"""

    @abstractmethod
    async def unload(self, model_id: str) -> None:
        """卸载模型。"""
