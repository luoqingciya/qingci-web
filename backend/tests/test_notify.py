"""邮件通知（SMTP）。

覆盖：未配置时静默跳过、配置后的发送与异常吞没、交卷通知开关、
待办摘要的内容组装（今日到期 / 已逾期 / 未来项的区分）。
SMTP 连接全程 monkeypatch，不真发邮件。
"""

from __future__ import annotations

from datetime import timedelta

import pytest
from fastapi.testclient import TestClient

from app.core.config import settings
from app.core.utils import utc_now_naive
from app.modules.notify import service as notify_service
from tests.auth_helpers import setup_account
from tests.test_exam_admin import EXAMS, _create_exam, _question
from tests.test_exam_mode import _import_participants, _start
from tests.test_exam_take import _import
from tests.test_workspace import _create_todo


@pytest.fixture
def smtp_ready(monkeypatch: pytest.MonkeyPatch) -> list[dict]:
    """把 settings 配成「SMTP 就绪」，并截获构建好的邮件（不真连 SMTP）。

    ``str(message)`` 里正文是 base64、主题是 RFC2047 编码——截获时**解码**，
    断言才能直接匹配中文内容。
    """
    monkeypatch.setattr(settings, "SMTP_HOST", "smtp.test")
    monkeypatch.setattr(settings, "SMTP_PORT", 465)
    monkeypatch.setattr(settings, "SMTP_USER", "noreply@test")
    monkeypatch.setattr(settings, "SMTP_PASSWORD", "secret")
    monkeypatch.setattr(settings, "NOTIFY_EMAIL", "owner@test")
    sent: list[dict] = []

    def fake_send(message) -> None:
        from email.header import decode_header

        def decoded(value: str) -> str:
            return "".join(
                part.decode(charset or "utf-8") if isinstance(part, bytes) else part
                for part, charset in decode_header(value)
            )

        sent.append(
            {
                "subject": decoded(str(message["Subject"])),
                "to": message["To"],
                "body": message.get_payload(decode=True).decode("utf-8"),
            }
        )

    monkeypatch.setattr(notify_service, "_send_via_smtp", fake_send)
    return sent


# ---------------- send_email ----------------


async def test_send_email_skips_when_not_configured(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    monkeypatch.setattr(settings, "SMTP_HOST", "")
    assert await notify_service.send_email("s", "b") is False


async def test_send_email_sends_when_ready(smtp_ready: list[dict]) -> None:
    assert await notify_service.send_email("测试主题", "正文") is True
    assert len(smtp_ready) == 1
    assert "测试主题" in smtp_ready[0]["subject"]
    assert smtp_ready[0]["to"] == "owner@test"


async def test_send_failure_never_raises(
    monkeypatch: pytest.MonkeyPatch, smtp_ready: list[dict]
) -> None:
    """SMTP 连接失败只记日志——通知不能拖垮业务流程。"""

    def boom(message) -> None:
        raise ConnectionError("网络不通")

    monkeypatch.setattr(notify_service, "_send_via_smtp", boom)
    assert await notify_service.send_email("s", "b") is False


# ---------------- 交卷通知 ----------------


def _exam_with_submission(client: TestClient) -> dict:
    """建一场已开放的考试，建名单（CSV）、进入并提交，返回提交响应数据。"""
    setup_account(client)
    exam = _create_exam(client, mode=2)
    _import_participants(client, exam["id"])
    _import(client, exam["id"], [_question()])
    client.patch(f"{EXAMS}/{exam['id']}", json={"status": 1})
    client.cookies.clear()  # 考生端点公开，无会话也可用

    start = _start(client, exam["token"]).json()["data"]
    assert start is not None and "submission_token" in start, start
    response = client.post(f"/api/exam/take/{exam['token']}/submit", json={
        "submission_token": start["submission_token"],
    })
    assert response.json()["code"] == 0, response.text
    return {"exam_title": exam["title"], **response.json()["data"]}


def test_exam_submit_notification_disabled_by_default(
    client: TestClient, smtp_ready: list[dict]
) -> None:
    """默认关：班级规模下每人一封容易扰民，用后台统计页查看。"""
    _exam_with_submission(client)
    assert smtp_ready == []


def test_exam_submit_notification_sent(
    client: TestClient, monkeypatch: pytest.MonkeyPatch, smtp_ready: list[dict]
) -> None:
    monkeypatch.setattr(settings, "NOTIFY_EXAM_SUBMIT", True)

    data = _exam_with_submission(client)

    assert len(smtp_ready) == 1
    subject = smtp_ready[0]["subject"]
    assert data["exam_title"] in subject
    assert data["name"] in subject
    assert smtp_ready[0]["to"] == "owner@test"


# ---------------- 待办摘要 ----------------


async def test_todo_digest_skips_when_empty(
    client: TestClient, db, monkeypatch: pytest.MonkeyPatch, smtp_ready: list[dict]
) -> None:
    setup_account(client)
    # 三天后的待办不在「今日到期 + 已逾期」范围内
    _create_todo(client, title="远期事项",
                 due_at=(utc_now_naive() + timedelta(days=3)).isoformat() + "Z")
    await db.rollback()  # 结束本会话事务，读到 HTTP 侧已提交的数据

    assert await notify_service.send_todo_digest(db) is False
    assert smtp_ready == []


async def test_todo_digest_lists_due_and_overdue(
    client: TestClient, db, monkeypatch: pytest.MonkeyPatch, smtp_ready: list[dict]
) -> None:
    setup_account(client)
    now = utc_now_naive()
    # 今日到期（今天之内、尚未过点）与已逾期各一条；未来三天的不到期不发
    _create_todo(client, title="今天到期事项",
                 due_at=(now + timedelta(hours=1)).isoformat() + "Z")
    _create_todo(client, title="逾期事项",
                 due_at=(now - timedelta(hours=2)).isoformat() + "Z")
    _create_todo(client, title="未来事项",
                 due_at=(now + timedelta(days=3)).isoformat() + "Z")
    await db.rollback()

    assert await notify_service.send_todo_digest(db) is True

    assert len(smtp_ready) == 1
    body = smtp_ready[0]["body"]
    assert "今天到期事项" in body
    assert "逾期事项" in body
    assert "未来事项" not in body
    # 「今日 / 逾期」的拆分取决于运行时刻（两道题可能都逾期），
    # 按同一口径重算期望值，跨零点运行也不脆
    items = [(now + timedelta(hours=1), "今天到期事项"), (now - timedelta(hours=2), "逾期事项")]
    overdue_expected = sum(1 for due, _ in items if due < now)
    today_expected = len(items) - overdue_expected
    assert f"今日到期 {today_expected}" in smtp_ready[0]["subject"]
    assert f"已逾期 {overdue_expected}" in smtp_ready[0]["subject"]


async def test_todo_digest_skips_when_smtp_not_configured(
    client: TestClient, db, monkeypatch: pytest.MonkeyPatch
) -> None:
    setup_account(client)
    now = utc_now_naive()
    _create_todo(client, title="今天到期事项",
                 due_at=(now + timedelta(hours=1)).isoformat() + "Z")
    monkeypatch.setattr(settings, "SMTP_HOST", "")
    await db.rollback()

    assert await notify_service.send_todo_digest(db) is False
