"""模型池：按 model_id 持有后端实例 + 引用计数 + 空闲卸载。"""

from __future__ import annotations

import asyncio
import logging
import time
from dataclasses import dataclass, field
from typing import Any

from .backends import BaseBackend, create_backend
from .config import get_settings
from .models import find_model_path

logger = logging.getLogger(__name__)


@dataclass
class ModelEntry:
    model_id: str
    backend_name: str
    backend: BaseBackend
    last_used: float = field(default_factory=time.time)
    inflight: int = 0


class ModelPool:
    """LRU 模型池。

    - 第一次 chat 时按 model_id 查找本地文件并加载到对应后端；
    - 引用计数 / 空闲计时双策略：空闲超过 `model_idle_timeout` 卸载；
    - 单模型并发受 `max_concurrent_per_model` 限制。
    """

    def __init__(self) -> None:
        self._entries: dict[str, ModelEntry] = {}
        self._semaphores: dict[str, asyncio.Semaphore] = {}
        self._lock = asyncio.Lock()
        self._idle_task: asyncio.Task | None = None

    def semaphore_for(self, model_id: str) -> asyncio.Semaphore:
        if model_id not in self._semaphores:
            settings = get_settings()
            n = max(1, settings.max_concurrent_per_model)
            self._semaphores[model_id] = asyncio.Semaphore(n)
        return self._semaphores[model_id]

    async def get(self, model_id: str) -> ModelEntry:
        async with self._lock:
            entry = self._entries.get(model_id)
            if entry is None:
                settings = get_settings()
                # 虚拟后端：model_id 直接就是后端名（无文件路径）
                if model_id.lower() in {"echo", "transformers", "llama_cpp", "llamacpp"}:
                    backend = create_backend(model_id)
                    # 大多数虚拟后端不真正加载文件
                    try:
                        await backend.load(model_id, "")
                    except Exception as exc:  # noqa: BLE001
                        logger.debug("virtual backend load noop: %s", exc)
                    entry = ModelEntry(
                        model_id=model_id,
                        backend_name=backend.name,
                        backend=backend,
                    )
                    self._entries[model_id] = entry
                    logger.info("loaded virtual backend %s", model_id)
                    return entry
                path = find_model_path(model_id)
                if path is None:
                    raise FileNotFoundError(
                        f"model '{model_id}' not found locally. "
                        f"please run `air pull {model_id}` first."
                    )
                backend = create_backend(settings.default_backend)
                await backend.load(model_id, str(path))
                entry = ModelEntry(
                    model_id=model_id,
                    backend_name=backend.name,
                    backend=backend,
                )
                self._entries[model_id] = entry
                logger.info("loaded model %s on backend %s", model_id, backend.name)
            entry.last_used = time.time()
            return entry

    async def touch(self, model_id: str) -> None:
        if model_id in self._entries:
            self._entries[model_id].last_used = time.time()

    async def unload(self, model_id: str) -> None:
        async with self._lock:
            entry = self._entries.pop(model_id, None)
        if entry is not None:
            await entry.backend.unload(model_id)
            logger.info("unloaded model %s", model_id)

    def list_loaded(self) -> list[dict[str, Any]]:
        return [
            {
                "model": e.model_id,
                "backend": e.backend_name,
                "last_used": e.last_used,
                "inflight": e.inflight,
            }
            for e in self._entries.values()
        ]

    async def start_idle_reaper(self) -> None:
        if self._idle_task is not None:
            return
        self._idle_task = asyncio.create_task(self._idle_reaper_loop())

    async def stop(self) -> None:
        if self._idle_task is not None:
            self._idle_task.cancel()
            try:
                await self._idle_task
            except asyncio.CancelledError:
                pass
            self._idle_task = None
        async with self._lock:
            ids = list(self._entries.keys())
        for mid in ids:
            await self.unload(mid)

    async def _idle_reaper_loop(self) -> None:
        settings = get_settings()
        timeout = max(10, settings.model_idle_timeout)
        while True:
            try:
                await asyncio.sleep(min(timeout, 30))
                now = time.time()
                async with self._lock:
                    stale = [
                        mid
                        for mid, e in self._entries.items()
                        if e.inflight == 0 and now - e.last_used > timeout
                    ]
                for mid in stale:
                    logger.info("idle reaper unloading %s", mid)
                    await self.unload(mid)
            except asyncio.CancelledError:
                raise
            except Exception as exc:  # noqa: BLE001
                logger.warning("idle reaper error: %s", exc)


_pool: ModelPool | None = None


def get_pool() -> ModelPool:
    global _pool
    if _pool is None:
        _pool = ModelPool()
    return _pool
