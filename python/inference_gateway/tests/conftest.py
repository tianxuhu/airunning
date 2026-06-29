"""测试公共 fixture。"""
from __future__ import annotations

import os
import sys
from pathlib import Path

import pytest

# 确保 src/ 布局可被 import
ROOT = Path(__file__).resolve().parents[1] / "src"
if str(ROOT) not in sys.path:
    sys.path.insert(0, str(ROOT))


@pytest.fixture
def echo_config(tmp_path: Path) -> dict:
    """最小配置：只启用 echo 后端。"""
    return {
        "host": "127.0.0.1",
        "port": 11435,
        "models_dir": str(tmp_path / "models"),
        "cache_dir": str(tmp_path / "cache"),
        "default_backend": "echo",
    }
