"""统一的 Pydantic 数据模型（对应 Rust 端 Internal IR）。"""

from __future__ import annotations

from typing import Any, Literal

from pydantic import BaseModel, ConfigDict, Field


# ---------- 工具（function calling） ----------

class ToolFunction(BaseModel):
    name: str
    description: str | None = None
    parameters: dict[str, Any] = Field(default_factory=dict)


class Tool(BaseModel):
    type: Literal["function"] = "function"
    function: ToolFunction


class ResponseFormat(BaseModel):
    type: Literal["text", "json_object", "json_schema"] = "text"
    json_schema: dict[str, Any] | None = None


class ToolCallFunction(BaseModel):
    name: str
    arguments: str


class ToolCall(BaseModel):
    id: str
    type: Literal["function"] = "function"
    function: ToolCallFunction


class ToolCallDelta(BaseModel):
    index: int
    id: str | None = None
    function_name: str | None = None
    arguments_delta: str | None = None


# ---------- 消息 / 请求 / 响应 ----------

class InternalMessage(BaseModel):
    """内部统一消息。"""

    model_config = ConfigDict(extra="ignore")

    role: Literal["system", "user", "assistant", "tool"]
    content: str = ""
    tool_calls: list[ToolCall] = Field(default_factory=list)
    tool_call_id: str | None = None


class InternalChatRequest(BaseModel):
    model_config = ConfigDict(extra="ignore")

    model: str
    messages: list[InternalMessage]
    temperature: float | None = None
    top_p: float | None = None
    top_k: int | None = None
    max_tokens: int | None = None
    stop: list[str] = Field(default_factory=list)
    stream: bool = False
    seed: int | None = None
    tools: list[Tool] = Field(default_factory=list)
    tool_choice: str | dict[str, Any] | None = None
    response_format: ResponseFormat | None = None


class InternalChatResponse(BaseModel):
    id: str
    model: str
    content: str = ""
    prompt_tokens: int = 0
    completion_tokens: int = 0
    finish_reason: str = "stop"
    tool_calls: list[ToolCall] = Field(default_factory=list)


class InternalChatChunk(BaseModel):
    id: str = ""
    model: str = ""
    delta: str = ""
    finish_reason: str | None = None
    tool_call_deltas: list[ToolCallDelta] = Field(default_factory=list)
    # 仅在最后一个 chunk（finish_reason 非空）上非零
    prompt_tokens: int = 0
    completion_tokens: int = 0


# ---------- Embeddings / Models ----------

class EmbeddingsRequest(BaseModel):
    model: str
    input: str | list[str]


class EmbeddingsResponse(BaseModel):
    model: str
    data: list[dict[str, Any]]
    usage: dict[str, int]


class ModelInfo(BaseModel):
    id: str
    name: str
    family: str | None = None
    size_bytes: int
    quantization: str | None = None
    context_length: int = 4096
    path: str
    modified_at: str | None = None
