"""测试 model pool：虚拟后端白名单、懒加载、错误处理。"""
from __future__ import annotations

import asyncio
from pathlib import Path

import pytest

from inference_gateway.pool import ModelPool, get_pool


def test_virtual_backend_whitelist(tmp_path: Path):
    """echo / transformers / llama_cpp / llamacpp 视为虚拟后端名，应直接 create_backend 而不读盘。"""
    pool = ModelPool()
    # 不写入任何文件也能 get("echo")
    be = asyncio.run(pool.get("echo"))
    assert be is not None
    assert be.backend.name == "echo"


def test_unknown_real_model_raises(tmp_path: Path):
    pool = ModelPool()
    with pytest.raises(FileNotFoundError):
        asyncio.run(pool.get("nonexistent-gguf-12345"))


def test_get_pool_singleton():
    a = get_pool()
    b = get_pool()
    assert a is b


def test_unload_idempotent():
    pool = ModelPool()
    asyncio.run(pool.unload("never-loaded-id"))
    # 不应抛异常


def test_list_loaded_initially_empty():
    pool = ModelPool()
    assert pool.list_loaded() == []
