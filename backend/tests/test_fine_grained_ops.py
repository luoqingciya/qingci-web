"""精细化设置测试：静默时段、告警历史、日志下载、动态参数、反代规则、IP 黑名单、踢除其他设备、本地快照导出、备份错峰与 SSH 分组。"""

from __future__ import annotations

import io
import tarfile
from pathlib import Path

from fastapi.testclient import TestClient

from app.core.config import settings
from app.core.runtime_settings import (
    effective_ai_config,
    effective_maintenance_config,
    effective_upload_config,
    invalidate_runtime_cache,
)
from tests.auth_helpers import TEST_PASSWORD, setup_account


def test_ops_quiet_hours_history_and_log_download(client: TestClient) -> None:
    setup_account(client)

    upd = client.put(
        "/api/ops/alerts/config",
        json={
            "enabled": True,
            "smtp_enabled": False,
            "smtp_host": "",
            "smtp_port": 465,
            "smtp_user": "",
            "smtp_from": "",
            "notify_email": "",
            "webhook_enabled": False,
            "webhook_provider": "generic",
            "alert_ssl_failure": True,
            "alert_ssl_expiring_days": 14,
            "alert_backup_failure": True,
            "alert_resource_enabled": True,
            "disk_threshold_pct": 85,
            "memory_threshold_pct": 90,
            "todo_digest_enabled": False,
            "todo_digest_hour": 8,
            "cooldown_minutes": 60,
            "quiet_hours_enabled": True,
            "quiet_start_hour": 23,
            "quiet_end_hour": 7,
            "alert_login_new_device": True,
            "alert_recovery_enabled": True,
            "audit_retain_days": 180,
        },
    )
    assert upd.status_code == 200, upd.text
    cfg = upd.json()["data"]
    assert cfg["quiet_hours_enabled"] is True
    assert cfg["quiet_start_hour"] == 23
    assert cfg["quiet_end_hour"] == 7
    assert cfg["alert_login_new_device"] is True
    assert cfg["alert_recovery_enabled"] is True
    assert cfg["audit_retain_days"] == 180

    # 触发一次测试发送以写入告警历史
    test_resp = client.post("/api/ops/alerts/test", json={"channel": "all"})
    assert test_resp.status_code == 200

    hist_resp = client.get("/api/ops/alerts/history", params={"page": 1, "page_size": 10})
    assert hist_resp.status_code == 200, hist_resp.text
    hist = hist_resp.json()["data"]
    assert hist["total"] >= 1
    assert hist["items"][0]["subject"] == "运维告警通道测试"

    # 日志下载
    dl = client.get("/api/ops/logs/download", params={"source": "app"})
    assert dl.status_code == 200
    assert "attachment" in dl.headers.get("content-disposition", "")


def test_runtime_settings_hot_override_and_isolation(
    client: TestClient, tmp_path: Path, monkeypatch
) -> None:
    setup_account(client)
    monkeypatch.setattr(settings, "CERT_DIR", str(tmp_path / "certs"))
    invalidate_runtime_cache()
    try:
        resp = client.put(
            "/api/ops/runtime-settings",
            json={
                "ai_enabled": True,
                "ai_base_url": "https://api.example.com/v1",
                "ai_api_key": "sk-super-secret-value",
                "ai_model": "gpt-4o-mini",
                "ai_timeout": 45.0,
                "upload_max_size_mb": 25,
                "image_max_edge": 1600,
                "image_quality": 85,
                "db_maintenance_interval_hours": 12,
                "snapshot_retain_days": 14,
            },
        )
        assert resp.status_code == 200, resp.text
        body = resp.json()["data"]
        assert body["ai_enabled"] is True
        assert body["has_ai_api_key"] is True
        assert "sk-super-secret-value" not in resp.text
        assert body["upload_max_size_mb"] == 25
        assert body["image_max_edge"] == 1600
        assert body["image_quality"] == 85
        assert body["db_maintenance_interval_hours"] == 12
        assert body["snapshot_retain_days"] == 14

        ai_enabled, base_url, api_key, model, timeout = effective_ai_config()
        assert ai_enabled is True
        assert base_url == "https://api.example.com/v1"
        assert api_key == "sk-super-secret-value"
        assert model == "gpt-4o-mini"
        assert timeout == 45.0
        assert effective_upload_config() == (25, 1600, 85)
        assert effective_maintenance_config() == (12, 14)

        # 验证已持久化到跨 worker 文件
        assert (tmp_path / "certs" / ".runtime-settings.json").is_file()
    finally:
        invalidate_runtime_cache()


def test_nginx_runtime_controls_ip_ban_and_proxy_rules(
    client: TestClient, tmp_path: Path, monkeypatch
) -> None:
    setup_account(client)
    monkeypatch.setattr(settings, "CERT_DIR", str(tmp_path / "certs"))
    monkeypatch.setattr(settings, "CERT_RELOAD_CMD", "")

    # 1. 更新 Nginx 高级控制参数
    upd = client.put(
        "/api/ssl/runtime-config",
        json={
            "site_domain": "ops.example.com",
            "force_https": False,
            "block_ip_direct": True,
            "enable_hsts": True,
            "client_max_body_mb": 64,
            "ip_blacklist": ["203.0.113.10", "198.51.100.0/24"],
        },
    )
    assert upd.status_code == 200, upd.text
    data = upd.json()["data"]
    assert data["block_ip_direct"] is True
    assert data["enable_hsts"] is True
    assert data["client_max_body_mb"] == 64
    assert data["ip_blacklist"] == ["203.0.113.10", "198.51.100.0/24"]

    env_text = (tmp_path / "certs" / ".runtime.env").read_text(encoding="utf-8")
    assert "BLOCK_IP_DIRECT=true" in env_text
    assert "ENABLE_HSTS=true" in env_text
    assert "CLIENT_MAX_BODY_MB=64" in env_text

    # 2. 一键封禁 IP
    ban = client.post("/api/ops/ip-ban", json={"ip": "203.0.113.99"})
    assert ban.status_code == 200, ban.text
    assert ban.json()["data"]["total_banned"] == 3
    assert "203.0.113.99" in (tmp_path / "certs" / ".ip-blacklist.txt").read_text(encoding="utf-8")

    # 3. 反向代理规则 CRUD + 注入防护
    bad = client.post(
        "/api/ssl/proxy-rules",
        json={
            "name": "bad",
            "domain": "bad.example.com",
            "upstream_url": "http://127.0.0.1:8080;evil",
        },
    )
    assert bad.status_code == 400

    created = client.post(
        "/api/ssl/proxy-rules",
        json={
            "name": "Alist",
            "domain": "pan.example.com",
            "upstream_url": "http://127.0.0.1:5244",
            "enabled": True,
            "websocket": True,
            "client_max_body_mb": 100,
            "remark": "网盘",
        },
    )
    assert created.status_code == 201, created.text
    rule_id = created.json()["data"]["id"]
    tsv = (tmp_path / "certs" / ".proxy-rules.tsv").read_text(encoding="utf-8")
    assert "pan.example.com|http://127.0.0.1:5244|1|100" in tsv

    updated = client.put(f"/api/ssl/proxy-rules/{rule_id}", json={"enabled": False})
    assert updated.status_code == 200
    assert updated.json()["data"]["enabled"] is False
    assert (tmp_path / "certs" / ".proxy-rules.tsv").read_text(encoding="utf-8").strip() == ""

    deleted = client.delete(f"/api/ssl/proxy-rules/{rule_id}")
    assert deleted.status_code == 200
    assert client.get("/api/ssl/proxy-rules").json()["data"] == []


def test_revoke_other_sessions_endpoint(client: TestClient) -> None:
    setup_account(client)
    first_cookie = dict(client.cookies)

    # 再用密码登录创建一个新会话
    client.cookies.clear()
    login2 = client.post("/api/auth/password/login", json={"password": TEST_PASSWORD})
    assert login2.status_code == 200

    sessions_before = client.get("/api/auth/sessions").json()["data"]["items"]
    assert len(sessions_before) == 2

    revoked = client.delete("/api/auth/sessions")
    assert revoked.status_code == 200, revoked.text
    assert revoked.json()["data"]["revoked"] == 1

    # 当前会话仍有效
    assert client.get("/api/auth/me").status_code == 200
    # 旧会话已失效
    client.cookies.clear()
    for k, v in first_cookie.items():
        client.cookies.set(k, v)
    assert client.get("/api/auth/me").status_code == 401


def test_backup_preferred_hour_local_export_and_shell_group(client: TestClient) -> None:
    setup_account(client)

    # WebDAV 错峰时段持久化
    cfg = client.put(
        "/api/backup/config",
        json={
            "enabled": False,
            "url": "",
            "username": "",
            "remote_dir": "/qingci-backup",
            "auto_interval_hours": 24,
            "preferred_hour": 3,
            "auto_mode": "incremental",
            "full_every_n": 7,
            "retention_count": 14,
            "include_uploads": True,
            "verify_tls": True,
        },
    )
    assert cfg.status_code == 200, cfg.text
    assert cfg.json()["data"]["preferred_hour"] == 3

    # 本地直接导出快照（无需 WebDAV）
    exp = client.post("/api/backup/local-export", json={"include_uploads": False})
    assert exp.status_code == 200, exp.text
    assert "gzip" in exp.headers.get("content-type", "")
    with tarfile.open(fileobj=io.BytesIO(exp.content), mode="r:gz") as tf:
        names = tf.getnames()
        assert "manifest.json" in names

    # SSH 主机分组持久化
    host = client.post(
        "/api/shell/hosts",
        json={
            "name": "生产机",
            "group_name": "生产",
            "host": "10.0.0.5",
            "port": 22,
            "username": "root",
            "auth_type": "password",
        },
    )
    assert host.status_code == 201, host.text
    assert host.json()["data"]["group_name"] == "生产"
    listed = client.get("/api/shell/hosts").json()["data"]
    assert any(h["group_name"] == "生产" for h in listed)
