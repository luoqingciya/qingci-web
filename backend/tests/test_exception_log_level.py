"""业务异常的日志级别。

「没登录」类是**正常流程的一部分**（前端每次加载都会问一次 `/api/auth/me`，退出后
那一次必然 401），记 INFO 即可；否则日志里全是黄色，真正需要看的告警会被淹掉。
但**真正的验证失败**必须保持 WARNING —— 那才是要看的。
"""

from __future__ import annotations

from collections.abc import Callable

from fastapi.testclient import TestClient
from loguru import logger

from tests.auth_helpers import setup_account


def _capture(call: Callable[[], object]) -> list[tuple[str, str]]:
    """执行一次请求，返回期间产生的 [(级别, 消息)]。"""
    records: list[tuple[str, str]] = []

    def sink(message: object) -> None:
        record = message.record  # type: ignore[attr-defined]
        records.append((record["level"].name, record["message"]))

    sink_id = logger.add(sink, level="DEBUG")
    try:
        call()
    finally:
        logger.remove(sink_id)
    return records


def _biz_records(records: list[tuple[str, str]]) -> list[tuple[str, str]]:
    return [item for item in records if "业务异常" in item[1]]


def test_unauthenticated_logs_at_info(client: TestClient) -> None:
    """未登录访问受保护接口 → INFO，不是 WARNING。"""
    setup_account(client)
    client.cookies.clear()

    records = _biz_records(_capture(lambda: client.get("/api/auth/me")))

    assert records, "应该产生一条业务异常日志"
    assert records[0][0] == "INFO", records


def test_real_auth_failure_still_warns(client: TestClient) -> None:
    """真正的验证失败仍要 WARNING，不能被一起降级。"""
    setup_account(client)

    records = _biz_records(
        _capture(lambda: client.post("/api/auth/password/login", json={"password": "wrong"}))
    )

    assert records, "应该产生一条业务异常日志"
    assert records[0][0] == "WARNING", records
