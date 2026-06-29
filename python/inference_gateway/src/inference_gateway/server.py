"""FastAPI 应用：内部 IR 端点 + 设置 / 拉取任务管理。"""

from __future__ import annotations

import asyncio
import logging
import platform
import shutil
import time
import uuid
from contextlib import asynccontextmanager
from pathlib import Path
from typing import Any, AsyncIterator

from fastapi import FastAPI, HTTPException, Request
from fastapi.responses import JSONResponse
from pydantic import BaseModel
from sse_starlette.sse import EventSourceResponse

from . import pull as pull_mod
from .config import get_settings
from .models import discover_local_models, find_model_path
from .pool import get_pool
from .schemas import (
    EmbeddingsRequest,
    EmbeddingsResponse,
    InternalChatRequest,
    InternalChatResponse,
    ModelInfo,
)

logger = logging.getLogger(__name__)


# ---------- 启动 / 关闭 ----------

@asynccontextmanager
async def lifespan(app: FastAPI) -> AsyncIterator[None]:
    settings = get_settings()
    settings.expanded_models_dir().mkdir(parents=True, exist_ok=True)
    settings.expanded_cache_dir().mkdir(parents=True, exist_ok=True)
    pool = get_pool()
    await pool.start_idle_reaper()
    logger.info("inference-gateway started on %s:%d", settings.host, settings.port)
    try:
        yield
    finally:
        await pool.stop()


app = FastAPI(title="AIRunning Inference Gateway", version="0.3.0", lifespan=lifespan)


@app.middleware("http")
async def access_log(request: Request, call_next):
    started = time.time()
    resp = await call_next(request)
    dur_ms = (time.time() - started) * 1000
    logger.info(
        "%s %s -> %d (%.1fms)",
        request.method,
        request.url.path,
        resp.status_code,
        dur_ms,
    )
    return resp


# ---------- 健康 / 设置 ----------

@app.get("/healthz")
async def healthz() -> dict:
    return {"status": "ok"}


@app.get("/internal/setup/status")
async def setup_status() -> dict:
    """首启检测：返回后端可用性、模型数量、首启标志等。"""
    settings = get_settings()
    models = discover_local_models()
    backend_available = _check_backend(settings.default_backend)
    return {
        "version": "0.3.0",
        "python": platform.python_version(),
        "platform": platform.platform(),
        "models_dir": str(settings.expanded_models_dir()),
        "models_count": len(models),
        "default_backend": settings.default_backend,
        "backend_available": backend_available,
        "is_first_run": _is_first_run(models, backend_available),
    }


def _check_backend(name: str) -> bool:
    """探测后端库是否安装。"""
    if name == "llama_cpp" or name == "llamacpp":
        try:
            import llama_cpp  # type: ignore # noqa: F401

            return True
        except Exception:  # noqa: BLE001
            return False
    if name == "vllm":
        try:
            import vllm  # type: ignore # noqa: F401

            return True
        except Exception:  # noqa: BLE001
            return False
    if name == "transformers":
        try:
            import transformers  # type: ignore # noqa: F401

            return True
        except Exception:  # noqa: BLE001
            return False
    return True


def _is_first_run(models: list, backend_available: bool) -> bool:
    return len(models) == 0 or not backend_available


class CompleteSetupRequest(BaseModel):
    first_run_complete: bool = True


@app.post("/internal/setup/complete")
async def setup_complete(req: CompleteSetupRequest) -> dict:
    """首启完成标志：写入 ~/.airunning/state.json。"""
    settings = get_settings()
    state_path = settings.expanded_models_dir().parent / "state.json"
    state_path.parent.mkdir(parents=True, exist_ok=True)
    import json

    state_path.write_text(
        json.dumps(
            {
                "first_run_complete": req.first_run_complete,
                "completed_at": time.time(),
            },
            ensure_ascii=False,
        ),
        encoding="utf-8",
    )
    return {"ok": True}


# ---------- 拉取模型 ----------

class PullRequest(BaseModel):
    name: str  # model_id, 如 "qwen2.5:7b-instruct-q4_K_M"


@app.post("/internal/pull")
async def internal_pull(req: PullRequest) -> dict:
    """启动下载任务，立即返回 task_id。"""
    settings = get_settings()
    entry = pull_mod.find_in_catalog(req.name)
    if entry is None:
        # 非内置模型：要求客户端传 repo / filename
        raise HTTPException(
            status_code=400,
            detail=(
                f"model '{req.name}' is not in the built-in catalog. "
                "v0.3 only supports catalog entries. to add custom repos, "
                "edit models_catalog.json or wait for v0.4."
            ),
        )
    repo = entry["hf_repo"]
    filename = entry["hf_file"]
    task = pull_mod.start_pull(
        model_id=req.name,
        repo=repo,
        filename=filename,
        models_dir=settings.expanded_models_dir(),
        hf_endpoint=settings.hf_endpoint,
    )
    return {"task_id": task.task_id, "status": task.status}


@app.get("/internal/pull/{task_id}")
async def internal_pull_status(task_id: str) -> dict:
    task = pull_mod.get_task(task_id)
    if task is None:
        raise HTTPException(status_code=404, detail=f"task not found: {task_id}")
    return task.to_dict()


@app.get("/internal/pull")
async def internal_pull_list() -> dict:
    return {"tasks": [t.to_dict() for t in pull_mod.list_tasks()]}


# ---------- 模型管理 ----------

class DeleteRequest(BaseModel):
    name: str


@app.post("/internal/delete")
async def internal_delete(req: DeleteRequest) -> dict:
    path = find_model_path(req.name)
    if path is None:
        raise HTTPException(status_code=404, detail=f"model not found: {req.name}")
    try:
        path.unlink()
    except OSError as e:
        raise HTTPException(status_code=500, detail=str(e)) from e
    return {"status": "ok", "deleted": req.name}


@app.post("/internal/models")
async def internal_models_list() -> dict:
    models = discover_local_models()
    return {
        "object": "list",
        "data": [
            ModelInfo(
                id=m.id,
                name=m.name,
                family=m._guess_family(),
                size_bytes=m.size_bytes,
                quantization=m.quantization,
                path=str(m.path),
                modified_at=m.modified_at,
            ).model_dump()
            for m in models
        ],
    }


@app.post("/internal/models/{model_id:path}")
async def internal_models_get(model_id: str) -> dict:
    p = find_model_path(model_id)
    if p is None:
        raise HTTPException(status_code=404, detail=f"model not found: {model_id}")
    st = p.stat()
    return {
        "id": model_id,
        "name": p.stem,
        "path": str(p),
        "size_bytes": st.st_size,
        "format": "gguf",
    }


@app.get("/internal/catalog")
async def internal_catalog() -> dict:
    return pull_mod.load_catalog()


# ---------- 推理 ----------

@app.post("/internal/chat", response_model=InternalChatResponse)
async def internal_chat(req: InternalChatRequest) -> InternalChatResponse:
    pool = get_pool()
    sem = pool.semaphore_for(req.model)
    async with sem:
        entry = await pool.get(req.model)
        entry.inflight += 1
        try:
            return await entry.backend.chat(req)
        finally:
            entry.inflight -= 1
            await pool.touch(req.model)


@app.post("/internal/chat/stream")
async def internal_chat_stream(req: InternalChatRequest) -> EventSourceResponse:
    pool = get_pool()
    sem = pool.semaphore_for(req.model)

    async def event_gen() -> AsyncIterator[dict]:
        async with sem:
            entry = await pool.get(req.model)
            entry.inflight += 1
            try:
                async for chunk in entry.backend.chat_stream(req):
                    yield {"event": "message", "data": chunk.model_dump_json()}
            finally:
                entry.inflight -= 1
                await pool.touch(req.model)
        yield {"event": "message", "data": "[DONE]"}

    return EventSourceResponse(event_gen())


@app.post("/internal/embeddings", response_model=EmbeddingsResponse)
async def internal_embeddings(req: EmbeddingsRequest) -> EmbeddingsResponse:
    pool = get_pool()
    sem = pool.semaphore_for(req.model)
    inputs = [req.input] if isinstance(req.input, str) else req.input
    async with sem:
        entry = await pool.get(req.model)
        entry.inflight += 1
        try:
            vecs = await entry.backend.embeddings(req.model, inputs)
        finally:
            entry.inflight -= 1
            await pool.touch(req.model)
    return EmbeddingsResponse(
        model=req.model,
        data=[{"index": i, "embedding": v, "object": "embedding"} for i, v in enumerate(vecs)],
        usage={
            "prompt_tokens": sum(max(1, len(s) // 4) for s in inputs),
            "total_tokens": sum(max(1, len(s) // 4) for s in inputs),
        },
    )
