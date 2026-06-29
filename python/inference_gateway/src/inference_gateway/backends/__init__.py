"""推理后端集合。"""

from .base import BaseBackend
from .echo import EchoBackend
from .llamacpp import LlamaCppBackend
from .transformers_backend import TransformersBackend

__all__ = ["BaseBackend", "EchoBackend", "LlamaCppBackend", "TransformersBackend"]


def create_backend(name: str) -> BaseBackend:
    """工厂方法。"""
    name = name.lower()
    if name == "llama_cpp" or name == "llamacpp":
        return LlamaCppBackend()
    if name == "transformers":
        return TransformersBackend()
    if name == "echo":
        return EchoBackend()
    raise ValueError(f"unknown backend: {name}")
