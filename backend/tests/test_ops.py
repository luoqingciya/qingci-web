"""运维中心、快捷命令云同步、监控历史、MySQL 指标、HTTPS 热配置与密钥灾备测试。"""

from __future__ import annotations

from pathlib import Path

from fastapi.testclient import TestClient

from app.core.config import settings
from tests.auth_helpers import TEST_PASSWORD, setup_account


def test_ops_alert_config_logs_and_audit_flow(client: TestClient) -> None:
    client.cookies.clear()
    assert client.get("/api/ops/alerts/config").status_code == 401
    assert client.get("/api/ops/logs").status_code == 401
    assert client.get("/api/ops/audit").status_code == 401

    setup_account(client)

    # 1. 默认告警配置读取
    cfg_resp = client.get("/api/ops/alerts/config")
    assert cfg_resp.status_code == 200, cfg_resp.text
    cfg = cfg_resp.json()["data"]
    assert cfg["enabled"] is False
    assert cfg["disk_threshold_pct"] == 85
    assert cfg["memory_threshold_pct"] == 90

    # 2. 更新配置（含加密存储的 Webhook URL 与 SMTP 授权码）
    upd_resp = client.put(
        "/api/ops/alerts/config",
        json={
            "enabled": True,
            "smtp_enabled": False,
            "smtp_host": "smtp.example.com",
            "smtp_port": 465,
            "smtp_user": "ops@example.com",
            "smtp_password": "secret-smtp-password",
            "smtp_from": "",
            "notify_email": "admin@example.com",
            "webhook_enabled": True,
            "webhook_provider": "wecom",
            "webhook_url": "https://qyapi.weixin.qq.com/cgi-bin/webhook/send?key=test",
            "webhook_secret": "SEC123456",
            "alert_ssl_failure": True,
            "alert_ssl_expiring_days": 10,
            "alert_backup_failure": True,
            "alert_resource_enabled": True,
            "disk_threshold_pct": 80,
            "memory_threshold_pct": 88,
            "todo_digest_enabled": True,
            "todo_digest_hour": 9,
            "cooldown_minutes": 30,
        },
    )
    assert upd_resp.status_code == 200, upd_resp.text
    updated = upd_resp.json()["data"]
    assert updated["enabled"] is True
    assert updated["has_smtp_password"] is True
    assert updated["has_webhook_url"] is True
    assert updated["has_webhook_secret"] is True
    assert updated["todo_digest_enabled"] is True
    assert updated["todo_digest_hour"] == 9
    assert updated["disk_threshold_pct"] == 80
    # 明文密钥不得出现在响应中
    assert "secret-smtp-password" not in upd_resp.text
    assert "SEC123456" not in upd_resp.text

    # 3. 运行日志查看（app 源可回退至进程内存环形缓冲或文件）
    log_resp = client.get("/api/ops/logs", params={"source": "app", "lines": 50})
    assert log_resp.status_code == 200, log_resp.text
    log_data = log_resp.json()["data"]
    assert log_data["source"] == "app"
    assert isinstance(log_data["lines"], list)
    assert isinstance(log_data["sources"], list)

    # 4. 审计日志应已记录刚才的告警配置变更
    audit_resp = client.get("/api/ops/audit", params={"module": "ops"})
    assert audit_resp.status_code == 200, audit_resp.text
    audit_data = audit_resp.json()["data"]
    assert audit_data["total"] >= 1
    assert any(item["action"] == "alert_config_update" for item in audit_data["items"])


def test_shell_snippets_cloud_crud(client: TestClient) -> None:
    setup_account(client)

    empty = client.get("/api/shell/snippets")
    assert empty.status_code == 200
    assert empty.json()["data"] == []

    created = client.post(
        "/api/shell/snippets",
        json={
            "name": "查看容器日志",
            "command": "docker logs --tail 100 qingci",
            "category": "容器",
        },
    )
    assert created.status_code == 201, created.text
    item = created.json()["data"]
    sid = item["id"]
    assert item["name"] == "查看容器日志"

    upd = client.put(
        f"/api/shell/snippets/{sid}",
        json={"name": "查看实时容器日志", "command": "docker logs -f --tail 50 qingci"},
    )
    assert upd.status_code == 200
    assert upd.json()["data"]["name"] == "查看实时容器日志"

    listed = client.get("/api/shell/snippets")
    assert len(listed.json()["data"]) == 1

    deleted = client.delete(f"/api/shell/snippets/{sid}")
    assert deleted.status_code == 200
    assert client.get("/api/shell/snippets").json()["data"] == []


def test_system_history_and_mysql_metrics(client: TestClient) -> None:
    setup_account(client)

    status_resp = client.get("/api/system/status")
    assert status_resp.status_code == 200
    db_info = status_resp.json()["data"]["database"]
    assert db_info["status"] == "up"
    assert db_info["max_connections"] >= 1
    assert db_info["threads_connected"] >= 1
    assert db_info["uptime_seconds"] >= 0

    hist_resp = client.get("/api/system/history", params={"limit": 60})
    assert hist_resp.status_code == 200, hist_resp.text
    hist = hist_resp.json()["data"]
    assert hist["interval_seconds"] == 60
    assert hist["count"] >= 1
    assert hist["points"][0]["timestamp"].endswith("Z")


def test_ssl_runtime_config_and_backup_recovery_bundle(
    client: TestClient, tmp_path: Path, monkeypatch
) -> None:
    setup_account(client)
    monkeypatch.setattr(settings, "CERT_DIR", str(tmp_path / "certs"))
    monkeypatch.setattr(settings, "CERT_RELOAD_CMD", "")

    # 1. 读取运行时 TLS 配置
    rt = client.get("/api/ssl/runtime-config")
    assert rt.status_code == 200, rt.text
    assert rt.json()["data"]["force_https"] is False

    # 2. 无有效证书时禁止开启 force_https
    bad = client.put(
        "/api/ssl/runtime-config",
        json={"site_domain": "example.com", "force_https": True},
    )
    assert bad.status_code == 400

    # 3. 仅修改主域名（force_https=False）应成功写入 .runtime.env
    ok_upd = client.put(
        "/api/ssl/runtime-config",
        json={"site_domain": "blog.example.com", "force_https": False},
    )
    assert ok_upd.status_code == 200, ok_upd.text
    assert ok_upd.json()["data"]["site_domain"] == "blog.example.com"
    override_file = tmp_path / "certs" / ".runtime.env"
    assert override_file.is_file()
    assert "SITE_DOMAIN=blog.example.com" in override_file.read_text(encoding="utf-8")

    # 4. 导出密钥灾备包：密码错误应拒绝，密码正确返回 FERNET_KEY
    bad_pw = client.post("/api/backup/recovery-bundle", json={"password": "wrong-password-123"})
    assert bad_pw.status_code == 401

    good_pw = client.post("/api/backup/recovery-bundle", json={"password": TEST_PASSWORD})
    assert good_pw.status_code == 200, good_pw.text
    bundle = good_pw.json()["data"]
    assert bundle["secrets"]["FERNET_KEY"] == settings.FERNET_KEY
    assert bundle["secrets"]["SECRET_KEY"] == settings.SECRET_KEY
    assert "FERNET_KEY=" in bundle["secrets_env_snippet"]
    assert len(bundle["restore_guide"]) >= 3


def test_log_preview_severity_and_masking() -> None:
    from app.modules.ops.service import _log_level, _log_preview

    assert _log_level("app", "10:22:22 | INFO | ERROR counts") == "INFO"
    assert _log_level("nginx_error", "2026/01/01 [crit] sample") == "ERROR"
    assert _log_level("gateway", "2026-01-01T10:22:00Z  WARN gateway") == "WARNING"
    for code, level in [(200, "INFO"), (404, "WARNING"), (503, "ERROR")]:
        assert _log_level("nginx_access", f'[now] "GET /error HTTP/1.1" {code} 30') == level
    for item in [
        "?ticket=sensitive&x=1",
        "Authorization: Bearer sensitive",
        "cookie: a=sensitive",
        '{"password":"sensitive phrase"}',
        "?access_token=sensitive",
    ]:
        assert "sensitive" not in _log_preview(item)
