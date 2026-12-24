"""回归测试只使用隔离测试数据库、模拟地址和临时配置目录。"""

import pytest
from fastapi.testclient import TestClient

from app.core.config import settings
from app.modules.auth import ip_guard
from tests.auth_helpers import login_with_password, setup_account

URL = "/api/ops/login-protection"


def test_protection_requires_login(client: TestClient) -> None:
    client.cookies.clear()
    assert client.get(URL).status_code == 401
    assert (
        client.post("/api/ops/ip-unban", json={"ip": "192.0.2.1", "kind": "auto"}).status_code
        == 401
    )


def test_policy_ban_and_manual_release(client: TestClient, monkeypatch: pytest.MonkeyPatch) -> None:
    ip = "2001:db8::8"
    monkeypatch.setattr(ip_guard, "client_address", lambda _: ip)
    setup_account(client)
    data = client.get(URL).json()["data"]
    assert data["rules"]["requests_per_minute"] == 20 and not data["bans"]
    rules = {**data["rules"], "failure_limit": 2, "ban_minutes": 3}
    assert client.put(URL, json={**rules, "burst": -1}).status_code in (400, 422)
    assert client.put(URL, json=rules).json()["data"] == rules
    for _ in range(2):
        assert login_with_password(client, "incorrect")["code"] != 0
    assert "IP" in login_with_password(client)["message"]
    assert client.put(URL, json={**rules, "failure_limit": 4, "ban_minutes": 20}).status_code == 200
    ban = client.get(URL).json()["data"]["bans"][0]
    assert ban["kind"] == "auto" and ban["ip"] == ip
    assert "密码" in ban["reason"] and 0 < ban["remaining"] <= 180
    assert client.post("/api/ops/ip-unban", json={"kind": "auto", "ip": ip}).status_code == 200
    assert not client.get(URL).json()["data"]["bans"]
    assert login_with_password(client)["code"] == 0
    audit = client.get("/api/ops/audit").json()["data"]["items"]
    assert {"ip_auto_ban", "login_policy_update", "login_ip_unban"} <= {
        row["action"] for row in audit
    }


def test_cross_endpoint_rate_and_reset(client: TestClient, monkeypatch: pytest.MonkeyPatch) -> None:
    monkeypatch.setattr(ip_guard, "client_address", lambda _: "192.0.2.12")
    setup_account(client)
    rules = client.get(URL).json()["data"]["rules"]
    assert client.put(URL, json={**rules, "requests_per_minute": 2, "burst": 2}).status_code == 200
    for _ in range(3):
        client.post("/api/auth/passkey/login/begin")
    blocked = client.post("/api/auth/password/login", json={"password": "not-used"})
    assert blocked.status_code == 429 and blocked.json()["code"] == 10004
    assert client.put(URL, json=rules).status_code == 200
    assert login_with_password(client)["code"] == 0


def test_blacklist_cidr_and_rollback(
    client: TestClient, monkeypatch: pytest.MonkeyPatch, tmp_path
) -> None:
    from app.modules.ssl import service

    monkeypatch.setattr(settings, "CERT_DIR", str(tmp_path))
    monkeypatch.setattr(settings, "CERT_RELOAD_CMD", "")
    monkeypatch.setattr(ip_guard, "client_address", lambda _: "192.0.2.12")
    setup_account(client)
    assert client.post("/api/ops/ip-ban", json={"ip": "192.0.2.0/24"}).status_code == 400
    assert client.post("/api/ops/ip-ban", json={"ip": "::/0"}).status_code == 400
    assert (
        client.put(
            "/api/ssl/runtime-config",
            json={
                "site_domain": "example.test",
                "force_https": False,
                "ip_blacklist": ["192.0.2.0/24"],
            },
        ).status_code
        == 400
    )
    assert (
        client.post(
            "/api/ops/ip-ban", json={"ip": "198.51.100.8/24", "reason": "手动策略"}
        ).status_code
        == 200
    )
    ban = client.get(URL).json()["data"]["bans"][0]
    assert (
        ban["ip"] == "198.51.100.0/24" and ban["reason"] == "手动策略" and ban["remaining"] is None
    )
    monkeypatch.setattr(settings, "CERT_RELOAD_CMD", "test")
    monkeypatch.setattr(service, "_run_reload_cmd_sync", lambda _: (False, "test failure"))
    request = {"ip": ban["ip"], "kind": "manual"}
    assert client.post("/api/ops/ip-unban", json=request).status_code >= 400
    assert client.get(URL).json()["data"]["bans"] == [ban]
    assert ban["ip"] in service._ip_blacklist_file().read_text()
    monkeypatch.setattr(service, "_run_reload_cmd_sync", lambda _: (True, "ok"))
    assert client.post("/api/ops/ip-unban", json=request).status_code == 200
    assert not client.get(URL).json()["data"]["bans"]
    assert not service._ip_blacklist_file().read_text()
