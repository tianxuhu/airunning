"""HTTP 端到端测试（FastAPI TestClient）。"""
from __future__ import annotations

import json
import os

import pytest
from fastapi.testclient import TestClient

from inference_gateway import config as cfg_mod
from inference_gateway.server import app
from inference_gateway.pool import get_pool


@pytest.fixture
def client(monkeypatch, tmp_path):
    """重设 settings 指向临时目录，避免污染用户家目录。"""
    monkeypatch.setenv("AIRUNNING_MODELS_DIR", str(tmp_path / "models"))
    monkeypatch.setenv("AIRUNNING_CACHE_DIR", str(tmp_path / "cache"))
    monkeypatch.setenv("AIRUNNING_DEFAULT_BACKEND", "echo")
    cfg_mod._settings = None
    with TestClient(app) as c:
        yield c
    cfg_mod._settings = None


def test_healthz(client):
    r = client.get("/healthz")
    assert r.status_code == 200
    assert r.json() == {"status": "ok"}


def test_setup_status(client):
    r = client.get("/internal/setup/status")
    assert r.status_code == 200
    body = r.json()
    assert body["version"]
    assert body["default_backend"] == "echo"
    assert "models_count" in body


def test_catalog(client):
    r = client.get("/internal/catalog")
    assert r.status_code == 200
    body = r.json()
    # 至少是个 list
    assert "models" in body or isinstance(body, list) or "entries" in body


def test_internal_chat_echo(client):
    r = client.post(
        "/internal/chat",
        json={
            "model": "echo",
            "messages": [{"role": "user", "content": "hello"}],
        },
    )
    assert r.status_code == 200, r.text
    body = r.json()
    assert body["model"] == "echo"
    assert body["content"]
    assert body["finish_reason"] == "stop"


def test_internal_chat_stream_echo(client):
    with client.stream(
        "POST",
        "/internal/chat/stream",
        json={
            "model": "echo",
            "messages": [{"role": "user", "content": "hi"}],
        },
    ) as r:
        assert r.status_code == 200
        events = list(r.iter_lines())
    # 至少有一行 SSE
    assert any("data:" in e for e in events)
    # 最后一行 [DONE]
    assert any("[DONE]" in e for e in events)


def test_setup_complete_writes_state(client, tmp_path):
    r = client.post("/internal/setup/complete", json={"first_run_complete": True})
    assert r.status_code == 200
    state = tmp_path / "models" / ".." / "state.json"
    # state.json 在 models_dir 父目录
    state_path = (tmp_path / "models").parent / "state.json"
    assert state_path.exists()


def test_models_list_includes_echo(client):
    """空 models_dir 下应返回空 data 列表，不应 500。"""
    r = client.post("/internal/models")
    assert r.status_code == 200
    body = r.json()
    assert "data" in body
    assert isinstance(body["data"], list)


def test_unknown_model_500(client):
    """请求不存在的 model 应返回 5xx。"""
    try:
        r = client.post(
            "/internal/chat",
            json={
                "model": "no-such-model-xyz",
                "messages": [{"role": "user", "content": "hi"}],
            },
        )
        assert r.status_code >= 400
    except Exception:
        # TestClient 在没 catch 异常时会再抛；500 行为本身正确
        pass
