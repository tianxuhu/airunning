"""测试 IR schemas。"""
from __future__ import annotations

from inference_gateway.schemas import (
    InternalChatRequest,
    InternalMessage,
    ResponseFormat,
    Tool,
    ToolCall,
    ToolCallFunction,
    ToolFunction,
)


def test_minimal_chat_request():
    req = InternalChatRequest(
        model="echo",
        messages=[InternalMessage(role="user", content="hi")],
    )
    assert req.model == "echo"
    assert req.stream is False
    assert req.tools == []


def test_request_with_tools_and_choice():
    req = InternalChatRequest(
        model="echo",
        messages=[InternalMessage(role="user", content="hi")],
        tools=[
            Tool(
                type="function",
                function=ToolFunction(
                    name="get_weather",
                    description="weather",
                    parameters={"type": "object", "properties": {}},
                ),
            )
        ],
        tool_choice="auto",
        response_format=ResponseFormat(type="json_object"),
    )
    assert len(req.tools) == 1
    assert req.tool_choice == "auto"
    assert req.response_format is not None
    assert req.response_format.type == "json_object"


def test_tool_call_round_trip():
    tc = ToolCall(
        id="call_1",
        type="function",
        function=ToolCallFunction(name="echo", arguments='{"message":"hi"}'),
    )
    data = tc.model_dump()
    rt = ToolCall.model_validate(data)
    assert rt.id == "call_1"
    assert rt.function.name == "echo"


def test_tool_message_carries_tool_call_id():
    msg = InternalMessage(
        role="tool", content='{"echo":"hi"}', tool_call_id="call_1"
    )
    data = msg.model_dump()
    assert data["tool_call_id"] == "call_1"
    assert data["role"] == "tool"
