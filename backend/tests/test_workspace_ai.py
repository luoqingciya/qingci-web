"""AI 助手骨架（规划书 10.3）。

用假 provider 覆盖提示词构造与结果解析，**不发起任何真实外部请求**。
"""

from __future__ import annotations

from typing import Any

import pytest
from fastapi.testclient import TestClient

from app.modules.workspace.ai import set_provider_override
from tests.auth_helpers import setup_account

PARSE = "/api/ws/ai/parse-todo"
SUMMARIZE = "/api/ws/ai/summarize"
STATUS = "/api/ws/ai/status"


class FakeProvider:
    """记录收到的消息并返回预设回复。"""

    def __init__(self, reply: str) -> None:
        self.reply = reply
        self.calls: list[list[dict[str, str]]] = []
        self.temperatures: list[float] = []

    async def chat(self, messages: list[dict[str, str]], *, temperature: float = 0.2) -> str:
        self.calls.append(messages)
        self.temperatures.append(temperature)
        return self.reply


class ExplodingProvider:
    """模拟上游异常。"""

    async def chat(self, messages: list[dict[str, str]], *, temperature: float = 0.2) -> str:
        raise RuntimeError("upstream down")


def _with_provider(provider: Any) -> None:
    set_provider_override(provider)


def _clear_provider() -> None:
    set_provider_override(None)


# ---------------- 开关 ----------------


def test_ai_status_disabled_by_default(client: TestClient) -> None:
    setup_account(client)

    body = client.get(STATUS).json()

    assert body["code"] == 0
    assert body["data"]["enabled"] is False


def test_parse_todo_returns_ai_disabled_when_off(client: TestClient) -> None:
    setup_account(client)

    response = client.post(PARSE, json={"text": "明天交报告"})

    assert response.status_code == 403
    assert response.json()["code"] == 32003


def test_summarize_returns_ai_disabled_when_off(client: TestClient) -> None:
    setup_account(client)

    response = client.post(SUMMARIZE, json={"text": "一些内容"})

    assert response.status_code == 403
    assert response.json()["code"] == 32003


def test_ai_endpoints_require_authentication(client: TestClient) -> None:
    assert client.get(STATUS).status_code == 401
    assert client.post(PARSE, json={"text": "x"}).status_code == 401


def test_ai_status_reflects_injected_provider(client: TestClient) -> None:
    setup_account(client)
    _with_provider(FakeProvider("{}"))
    try:
        assert client.get(STATUS).json()["data"]["enabled"] is True
    finally:
        _clear_provider()


# ---------------- 待办解析 ----------------


def test_parse_todo_with_plain_json(client: TestClient) -> None:
    setup_account(client)
    provider = FakeProvider(
        '{"title": "交报告", "description": "给张老师", '
        '"due_at": "2026-10-13T09:00:00Z", "priority": 3}'
    )
    _with_provider(provider)
    try:
        body = client.post(PARSE, json={"text": "明天上午给张老师交报告，很重要"}).json()
    finally:
        _clear_provider()

    parsed = body["data"]["parsed"]
    assert parsed["title"] == "交报告"
    assert parsed["description"] == "给张老师"
    assert parsed["due_at"] == "2026-10-13T09:00:00Z"
    assert parsed["priority"] == 3
    # 提示词里应带上当前时间，便于模型解析相对时间
    assert "当前时间是" in provider.calls[0][0]["content"]


def test_parse_todo_extracts_json_from_code_fence(client: TestClient) -> None:
    setup_account(client)
    _with_provider(
        FakeProvider('好的，解析结果如下：\n```json\n{"title": "买牛奶", "priority": 1}\n```')
    )
    try:
        body = client.post(PARSE, json={"text": "买牛奶"}).json()
    finally:
        _clear_provider()

    assert body["data"]["parsed"]["title"] == "买牛奶"
    assert body["data"]["parsed"]["priority"] == 1


def test_parse_todo_clamps_priority(client: TestClient) -> None:
    setup_account(client)
    _with_provider(FakeProvider('{"title": "x", "priority": 99}'))
    try:
        body = client.post(PARSE, json={"text": "x"}).json()
    finally:
        _clear_provider()

    assert body["data"]["parsed"]["priority"] == 3


def test_parse_todo_falls_back_to_input_as_title(client: TestClient) -> None:
    setup_account(client)
    _with_provider(FakeProvider('{"priority": 2}'))
    try:
        body = client.post(PARSE, json={"text": "原始输入文本"}).json()
    finally:
        _clear_provider()

    assert body["data"]["parsed"]["title"] == "原始输入文本"


def test_parse_todo_unparseable_reply_returns_upstream_error(
    client: TestClient,
) -> None:
    setup_account(client)
    _with_provider(FakeProvider("抱歉，我无法理解"))
    try:
        response = client.post(PARSE, json={"text": "x"})
    finally:
        _clear_provider()

    assert response.status_code == 502
    assert response.json()["code"] == 32004


def test_upstream_failure_is_mapped_to_business_error(client: TestClient) -> None:
    setup_account(client)
    _with_provider(ExplodingProvider())
    try:
        response = client.post(PARSE, json={"text": "x"})
    finally:
        _clear_provider()

    assert response.status_code == 502
    assert response.json()["code"] == 32004


# ---------------- 摘要 / 改写 ----------------


def test_summarize_returns_provider_text(client: TestClient) -> None:
    setup_account(client)
    provider = FakeProvider("这是一句话摘要。")
    _with_provider(provider)
    try:
        body = client.post(SUMMARIZE, json={"text": "很长的笔记内容"}).json()
    finally:
        _clear_provider()

    assert body["data"]["result"] == "这是一句话摘要。"
    assert "压缩成一句话摘要" in provider.calls[0][1]["content"]


def test_rewrite_uses_rewrite_instruction(client: TestClient) -> None:
    setup_account(client)
    provider = FakeProvider("改写后的内容")
    _with_provider(provider)
    try:
        body = client.post(SUMMARIZE, json={"text": "原始内容", "mode": "rewrite"}).json()
    finally:
        _clear_provider()

    assert body["data"]["result"] == "改写后的内容"
    assert "改写得更清晰" in provider.calls[0][1]["content"]


def test_summarize_rejects_unknown_mode(client: TestClient) -> None:
    setup_account(client)

    response = client.post(SUMMARIZE, json={"text": "x", "mode": "translate"})

    assert response.status_code == 400
    assert response.json()["code"] == 10001


async def test_openai_provider_reuses_and_closes_http_client(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    import httpx

    from app.modules.workspace.ai import OpenAICompatibleProvider

    created_clients: list[Any] = []

    class FakeResponse:
        def raise_for_status(self) -> None:
            return None

        def json(self) -> dict[str, Any]:
            return {"choices": [{"message": {"content": "ok"}}]}

    class FakeAsyncClient:
        def __init__(self, *, timeout: float) -> None:
            self.timeout = timeout
            self.is_closed = False
            self.posts = 0
            created_clients.append(self)

        async def post(self, url: str, *, headers: dict[str, str], json: dict[str, Any]) -> Any:
            self.posts += 1
            return FakeResponse()

        async def aclose(self) -> None:
            self.is_closed = True

    monkeypatch.setattr(httpx, "AsyncClient", FakeAsyncClient)

    provider = OpenAICompatibleProvider(
        base_url="https://example.invalid/v1",
        api_key="sk-test",
        model="gpt-test",
        timeout=10.0,
    )
    assert await provider.chat([{"role": "user", "content": "hi"}]) == "ok"
    assert await provider.chat([{"role": "user", "content": "again"}]) == "ok"
    assert len(created_clients) == 1
    assert created_clients[0].posts == 2

    await provider.aclose()
    assert created_clients[0].is_closed is True
