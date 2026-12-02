"""同站跨子域 CSRF 防护（``app.core.csrf``）。

场景：www / blog / share / exam 与 admin 共享主域，``SameSite=Lax`` 会把它们
视作同一个 Site，因此公开子域上的一个表单即可带着管理端 Cookie 打后台接口。
"""

from __future__ import annotations

from fastapi.testclient import TestClient

LOGIN = "/api/auth/password/login"
FORBIDDEN = 20005


def test_cross_site_write_is_rejected(client: TestClient) -> None:
    response = client.post(
        LOGIN,
        json={"password": "whatever-12345"},
        headers={"origin": "https://evil.example.com"},
    )

    assert response.status_code == 403
    assert response.json()["code"] == FORBIDDEN


def test_cross_site_fetch_metadata_is_rejected(client: TestClient) -> None:
    """没有 Origin 但声明跨站（老浏览器 / 个别请求类型）同样拒绝。"""
    response = client.post(
        LOGIN,
        json={"password": "whatever-12345"},
        headers={"sec-fetch-site": "cross-site"},
    )

    assert response.status_code == 403
    assert response.json()["code"] == FORBIDDEN


def test_same_origin_write_is_allowed(client: TestClient) -> None:
    response = client.post(
        LOGIN,
        json={"password": "whatever-12345"},
        headers={"origin": "http://testserver"},
    )

    # 通过了 CSRF 闸门，落到业务层（单账号尚未初始化 → 20000）
    assert response.status_code != 403
    assert response.json()["code"] != FORBIDDEN


def test_developer_origin_is_trusted(client: TestClient) -> None:
    """本地开发经 Vite 代理访问时 Host 已被改写，靠 CORS_ORIGINS 白名单放行。"""
    response = client.post(
        LOGIN,
        json={"password": "whatever-12345"},
        headers={"origin": "http://localhost:5173"},
    )

    assert response.status_code != 403


def test_read_requests_are_not_affected(client: TestClient) -> None:
    response = client.get("/api/health", headers={"origin": "https://evil.example.com"})

    assert response.status_code == 200
    assert response.json()["code"] == 0


def test_origin_null_is_rejected(client: TestClient) -> None:
    """沙箱 iframe 发起的请求 Origin 为字符串 ``null``，必须拒绝。"""
    response = client.post(
        LOGIN,
        json={"password": "whatever-12345"},
        headers={"origin": "null"},
    )

    assert response.status_code == 403
    assert response.json()["code"] == FORBIDDEN


def test_same_site_fetch_metadata_is_rejected(client: TestClient) -> None:
    """公开子域跨向后台属于 same-site 而非 same-origin，缺少 Origin 时也必须拒绝。"""
    response = client.post(
        LOGIN,
        json={"password": "whatever-12345"},
        headers={"sec-fetch-site": "same-site"},
    )

    assert response.status_code == 403
    assert response.json()["code"] == FORBIDDEN


def test_https_proxy_same_origin_allowed_and_subdomain_rejected(client: TestClient) -> None:
    """OpenResty 终结 TLS 后应按 X-Forwarded-Proto 还原 https 同源，同时拒绝同站其它子域。"""
    allowed = client.post(
        LOGIN,
        json={"password": "whatever-12345"},
        headers={
            "host": "admin.example.com",
            "x-forwarded-proto": "https",
            "origin": "https://admin.example.com",
        },
    )
    assert allowed.status_code != 403

    rejected = client.post(
        LOGIN,
        json={"password": "whatever-12345"},
        headers={
            "host": "admin.example.com",
            "x-forwarded-proto": "https",
            "origin": "https://blog.example.com",
        },
    )
    assert rejected.status_code == 403
    assert rejected.json()["code"] == FORBIDDEN
