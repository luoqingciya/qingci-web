"""P0 冒烟测试：应用可启动、路由挂载正确、文档可访问。"""

from __future__ import annotations

from fastapi.testclient import TestClient

from app.modules import ROUTERS

EXPECTED_PREFIXES = {
    "/home",
    "/auth",
    "/backup",
    "/blog",
    "/share",
    "/shell",
    "/ssl",
    "/system",
    "/ops",
    "/ws",
    "/exam",
    "/search",
    "/upload",
}


def test_health_returns_unified_envelope(client: TestClient) -> None:
    response = client.get("/api/health")

    assert response.status_code == 200
    body = response.json()
    assert body["code"] == 0
    assert body["message"] == "ok"
    assert body["data"]["status"] == "ok"
    # 时间必须是带时区的 ISO 8601（UTC 以 Z 结尾）
    assert body["data"]["time"].endswith("Z")


def test_root_returns_service_info(client: TestClient) -> None:
    body = client.get("/").json()

    assert body["code"] == 0
    assert body["data"]["app"] == "qingci-web"


def test_openapi_available(client: TestClient) -> None:
    assert client.get("/openapi.json").status_code == 200
    assert client.get("/docs").status_code == 200


def test_all_modules_are_mounted() -> None:
    prefixes = {router.prefix for router in ROUTERS}

    assert prefixes == EXPECTED_PREFIXES
    assert len(ROUTERS) == len(EXPECTED_PREFIXES)
