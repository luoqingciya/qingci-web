"""服务器状态监控模块测试。"""

from __future__ import annotations

from fastapi.testclient import TestClient

from tests.auth_helpers import setup_account


def test_system_status_requires_auth(client: TestClient) -> None:
    client.cookies.clear()
    resp = client.get("/api/system/status")
    assert resp.status_code == 401


def test_system_status_returns_telemetry_and_runtime_summary(client: TestClient) -> None:
    setup_account(client)
    resp = client.get("/api/system/status")
    assert resp.status_code == 200, resp.text
    body = resp.json()
    assert body["code"] == 0
    data = body["data"]

    assert data["collected_at"].endswith("Z")
    assert isinstance(data["host"]["hostname"], str)
    assert data["cpu"]["logical_cores"] >= 1
    assert 0.0 <= data["cpu"]["usage_percent"] <= 100.0
    assert data["memory"]["total_bytes"] > 0
    assert 0.0 <= data["memory"]["usage_percent"] <= 100.0
    assert isinstance(data["disks"], list)
    assert isinstance(data["networks"], list)
    assert isinstance(data["top_processes"], list)

    assert data["app"]["accel"]["enabled"] is True
    assert data["app"]["accel"]["backend"] == "rust"
    assert data["database"]["status"] == "up"
    assert data["gateway"]["status"] in {"up", "offline"}
    assert data["ssl"]["total"] == 0
    assert "cert_dir" in data["ssl"]
