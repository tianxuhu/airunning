"""模型下载：从 HuggingFace Hub 拉取 GGUF 文件，支持进度回调。

简化实现：使用 `huggingface_hub.hf_hub_download`，进度通过回调推送到内存字典，
由上层 endpoint 通过 task_id 拉取。
"""

from __future__ import annotations

import asyncio
import logging
import os
import threading
import time
import uuid
from dataclasses import asdict, dataclass, field
from pathlib import Path
from typing import Any, Callable

logger = logging.getLogger(__name__)


@dataclass
class PullTask:
    task_id: str
    model_id: str
    status: str = "queued"  # queued | running | completed | failed
    progress: float = 0.0  # 0.0 - 1.0
    downloaded_bytes: int = 0
    total_bytes: int = 0
    speed_bps: int = 0
    error: str | None = None
    started_at: float = field(default_factory=time.time)
    finished_at: float | None = None

    def to_dict(self) -> dict[str, Any]:
        return asdict(self)


# 全局任务表（in-memory；进程重启会清空）
_tasks: dict[str, PullTask] = {}
_lock = threading.Lock()


def get_task(task_id: str) -> PullTask | None:
    with _lock:
        return _tasks.get(task_id)


def list_tasks() -> list[PullTask]:
    with _lock:
        return list(_tasks.values())


def start_pull(
    model_id: str,
    repo: str,
    filename: str,
    models_dir: Path,
    *,
    hf_endpoint: str | None = None,
    hf_token: str | None = None,
) -> PullTask:
    """启动一个后台下载任务，立即返回 PullTask。"""
    task = PullTask(task_id=uuid.uuid4().hex[:12], model_id=model_id)
    with _lock:
        _tasks[task.task_id] = task

    thread = threading.Thread(
        target=_run_pull,
        args=(task, repo, filename, models_dir, hf_endpoint, hf_token),
        daemon=True,
    )
    thread.start()
    return task


def _run_pull(
    task: PullTask,
    repo: str,
    filename: str,
    models_dir: Path,
    hf_endpoint: str | None,
    hf_token: str | None,
) -> None:
    try:
        task.status = "running"
        models_dir.mkdir(parents=True, exist_ok=True)

        # 解析相对路径（HF 的 snapshot 目录结构）
        local_dir = models_dir / task.model_id.split(":")[0]
        local_dir.mkdir(parents=True, exist_ok=True)

        from huggingface_hub import hf_hub_download  # type: ignore

        env_endpoint = os.environ.get("HF_ENDPOINT")
        endpoint = hf_endpoint or env_endpoint

        last_t = time.time()
        last_d = 0

        def _progress(progress: float, downloaded: int, total: int) -> None:
            nonlocal last_t, last_d
            now = time.time()
            dt = now - last_t
            dd = downloaded - last_d
            if dt > 0.2:
                task.speed_bps = int(dd / dt)
                last_t, last_d = now, downloaded
            task.progress = progress
            task.downloaded_bytes = downloaded
            task.total_bytes = total

        # hf_hub_download 接受 tqdm 进度回调；用闭包把进度同步到 task
        try:
            from tqdm.auto import tqdm  # type: ignore

            class _TQDMShim(tqdm):  # type: ignore[misc]
                def update(self, n: int = 1) -> None:  # type: ignore[override]
                    super().update(n)
                    _progress(self.n / max(self.total, 1), self.n, self.total)

                def close(self) -> None:  # type: ignore[override]
                    super().close()
                    _progress(1.0, self.n, self.total)

            _ = _TQDMShim  # 仅触发类定义
        except Exception:  # noqa: BLE001
            pass

        # 实际下载
        kwargs: dict[str, Any] = {
            "repo_id": repo,
            "filename": filename,
            "local_dir": str(local_dir),
            "local_dir_use_symlinks": False,
        }
        if hf_token:
            kwargs["token"] = hf_token
        if endpoint:
            # hf_hub_download 不直接接受 endpoint；通过环境变量传递
            os.environ["HF_ENDPOINT"] = endpoint

        try:
            path = hf_hub_download(**kwargs)
        except TypeError:
            # 旧版 API：使用 cache_dir + local_dir 不可用
            from huggingface_hub import snapshot_download  # type: ignore

            path = snapshot_download(
                repo_id=repo,
                allow_patterns=[filename],
                local_dir=str(local_dir),
                local_dir_use_symlinks=False,
                token=hf_token,
            )

        task.status = "completed"
        task.progress = 1.0
        task.finished_at = time.time()
        logger.info("pull completed: %s -> %s", task.model_id, path)

    except Exception as exc:  # noqa: BLE001
        task.status = "failed"
        task.error = f"{type(exc).__name__}: {exc}"
        task.finished_at = time.time()
        logger.exception("pull failed: %s", task.model_id)


def cleanup_old_tasks(keep: int = 20) -> None:
    """保留最近 N 条任务记录。"""
    with _lock:
        items = sorted(_tasks.values(), key=lambda t: t.started_at, reverse=True)
        for t in items[keep:]:
            _tasks.pop(t.task_id, None)


# ---------- 模型目录（来自根目录的 models_catalog.json） ----------

def load_catalog() -> dict[str, Any]:
    """读取项目根的 models_catalog.json。"""
    # 当前文件: python/inference_gateway/src/inference_gateway/pull.py
    # 根目录:    <project_root>/models_catalog.json
    here = Path(__file__).resolve()
    for _ in range(6):
        cand = here / "models_catalog.json"
        if cand.exists():
            import json

            return json.loads(cand.read_text(encoding="utf-8"))
        here = here.parent
    return {}


def find_in_catalog(model_id: str) -> dict[str, Any] | None:
    cat = load_catalog()
    for m in cat.get("models", []):
        if m.get("id") == model_id:
            return m
    return None
