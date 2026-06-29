"""模型管理：发现本地模型、解析 model id、下载/校验。"""

from __future__ import annotations

import os
import re
from dataclasses import dataclass
from pathlib import Path
from typing import Iterable

from .config import get_settings


@dataclass
class LocalModel:
    """本地模型文件。"""

    id: str  # 如 `qwen2.5:7b-instruct-q4_K_M`
    name: str
    path: Path
    size_bytes: int
    format: str  # gguf | safetensors
    quantization: str | None
    modified_at: str | None

    def to_dict(self) -> dict:
        return {
            "id": self.id,
            "name": self.name,
            "path": str(self.path),
            "size": self.size_bytes,
            "size_bytes": self.size_bytes,
            "format": self.format,
            "quantization": self.quantization,
            "modified_at": self.modified_at,
            "details": {
                "format": self.format,
                "family": self._guess_family(),
                "quantization_level": self.quantization,
            },
        }

    def _guess_family(self) -> str:
        name = self.id.split(":")[0].lower()
        for family in ("qwen", "llama", "mistral", "deepseek", "phi", "glm", "gemma"):
            if family in name:
                return family
        return name


_QQ_RE = re.compile(r"-(q\d+_k_[a-z]+|q\d+_\d+|q\d+)", re.IGNORECASE)


def _detect_quant(filename: str) -> str | None:
    m = _QQ_RE.search(filename)
    if m:
        return m.group(1).upper()
    return None


def discover_local_models() -> list[LocalModel]:
    """扫描 models_dir，返回所有可识别的模型。"""
    settings = get_settings()
    base = settings.expanded_models_dir()
    if not base.exists():
        return []

    models: list[LocalModel] = []
    for path in base.rglob("*.gguf"):
        st = path.stat()
        name = path.stem
        # 尝试从父目录推断家族
        family = path.parent.name if path.parent != base else name
        full_id = f"{family}:{name}" if family != name else name
        models.append(
            LocalModel(
                id=full_id,
                name=name,
                path=path,
                size_bytes=st.st_size,
                format="gguf",
                quantization=_detect_quant(path.name),
                modified_at=_isoformat(st.st_mtime),
            )
        )
    return models


def find_model_path(model_id: str) -> Path | None:
    """根据 model_id 查找本地模型文件。"""
    for m in discover_local_models():
        if m.id == model_id or m.name == model_id:
            return m.path
    return None


def _isoformat(mtime: float) -> str:
    import datetime as _dt

    return _dt.datetime.fromtimestamp(mtime, tz=_dt.timezone.utc).isoformat()
