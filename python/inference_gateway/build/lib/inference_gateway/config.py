"""配置：环境变量 + 默认值。"""

from __future__ import annotations

import os
from pathlib import Path

from pydantic_settings import BaseSettings, SettingsConfigDict


def _expand_user(p: str) -> str:
    return str(Path(p).expanduser())


class Settings(BaseSettings):
    """运行时配置，全部从环境变量读取。"""

    model_config = SettingsConfigDict(
        env_prefix="AIRUNNING_",
        env_file=".env",
        env_file_encoding="utf-8",
        extra="ignore",
    )

    host: str = "127.0.0.1"
    port: int = 11435
    log_level: str = "info"

    models_dir: str = "~/.airunning/models"
    cache_dir: str = "~/.airunning/cache"

    # 后端选择：llama_cpp | vllm | transformers | auto
    default_backend: str = "llama_cpp"

    # HF 镜像
    hf_endpoint: str = "https://huggingface.co"
    hf_mirror: str = "https://hf-mirror.com"

    # 并发
    max_concurrent_per_model: int = 4
    model_idle_timeout: int = 300

    # llama.cpp
    gpu_layers: int = -1
    context_length: int = 4096

    def expanded_models_dir(self) -> Path:
        return Path(_expand_user(self.models_dir))

    def expanded_cache_dir(self) -> Path:
        return Path(_expand_user(self.cache_dir))


_settings: Settings | None = None


def get_settings() -> Settings:
    global _settings
    if _settings is None:
        _settings = Settings()
    return _settings
