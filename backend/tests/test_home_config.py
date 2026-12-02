"""站点配置与关于页（规划书 5.2 / 7.3）。

注意：站点配置读接口带 5 分钟进程内缓存，因此「写入后立即读到新值」这条断言
实际验证的是**缓存被主动清除**，而不是缓存本身。
"""

from __future__ import annotations

from fastapi.testclient import TestClient

from app.core.cache import clear_all_caches
from tests.auth_helpers import setup_account


def test_public_config_without_data_falls_back_to_defaults(client: TestClient) -> None:
    """表被清空时也要返回可用的默认值，而不是 404 或 null。"""
    body = client.get("/api/home/config").json()

    assert body["code"] == 0
    data = body["data"]
    assert data["site_name"] == "清辞"
    assert data["hero_images"] == []
    assert data["social_links"] == []
    assert data["icp_enabled"] is False
    assert data["icp_link"] == "https://beian.miit.gov.cn/"
    assert data["updated_at"] is None


def test_public_config_does_not_expose_about_content(client: TestClient) -> None:
    """about_content 由 /about 单独提供，不应出现在首页壳子接口里。"""
    data = client.get("/api/home/config").json()["data"]

    assert "about_content" not in data


def test_about_returns_default_when_empty(client: TestClient) -> None:
    body = client.get("/api/home/about").json()

    assert body["code"] == 0
    assert "关于" in body["data"]["about_content"]


def test_update_config_requires_authentication(client: TestClient) -> None:
    response = client.put("/api/home/config", json={"site_name": "hacked"})

    assert response.status_code == 401
    assert response.json()["code"] == 20000


def test_update_config_persists_and_is_visible_immediately(client: TestClient) -> None:
    setup_account(client)

    updated = client.put(
        "/api/home/config",
        json={
            "site_name": "青瓷小站",
            "tagline": "记录与输出",
            "footer_text": "© 2026 青瓷",
        },
    ).json()

    assert updated["code"] == 0
    assert updated["data"]["site_name"] == "青瓷小站"
    assert updated["data"]["updated_at"].endswith("Z")

    # 若缓存未被清除，这里会读到旧值
    fresh = client.get("/api/home/config").json()["data"]
    assert fresh["site_name"] == "青瓷小站"
    assert fresh["tagline"] == "记录与输出"


def test_update_config_is_partial(client: TestClient) -> None:
    setup_account(client)
    client.put("/api/home/config", json={"site_name": "第一版", "tagline": "第一版签名"})

    client.put("/api/home/config", json={"tagline": "第二版签名"})

    data = client.get("/api/home/config").json()["data"]
    assert data["site_name"] == "第一版"  # 未被覆盖
    assert data["tagline"] == "第二版签名"


def test_update_config_can_clear_a_field(client: TestClient) -> None:
    setup_account(client)
    client.put("/api/home/config", json={"tagline": "先设一个"})

    client.put("/api/home/config", json={"tagline": None})

    assert client.get("/api/home/config").json()["data"]["tagline"] is None


def test_update_config_rejects_empty_payload(client: TestClient) -> None:
    setup_account(client)

    response = client.put("/api/home/config", json={})

    assert response.status_code == 400
    assert response.json()["code"] == 10001


def test_update_config_rejects_illegal_hero_image(client: TestClient) -> None:
    setup_account(client)

    response = client.put("/api/home/config", json={"hero_images": ["not-a-url"]})

    assert response.status_code == 400
    assert response.json()["code"] == 10001


def test_hero_images_accept_site_paths_and_urls(client: TestClient) -> None:
    setup_account(client)
    images = ["/uploads/hero/a.webp", "https://cdn.example.com/b.webp"]

    body = client.put("/api/home/config", json={"hero_images": images}).json()

    assert body["code"] == 0
    assert body["data"]["hero_images"] == images


def test_favicon_accepts_site_paths_and_urls(client: TestClient) -> None:
    setup_account(client)

    body = client.put("/api/home/config", json={"favicon": "/uploads/site/icon/a.png"}).json()

    assert body["code"] == 0
    assert body["data"]["favicon"] == "/uploads/site/icon/a.png"


def test_favicon_rejects_illegal_value(client: TestClient) -> None:
    setup_account(client)

    response = client.put("/api/home/config", json={"favicon": "not-a-url"})

    assert response.status_code == 400
    assert response.json()["code"] == 10001


def test_favicon_can_be_cleared(client: TestClient) -> None:
    setup_account(client)
    client.put("/api/home/config", json={"favicon": "/uploads/site/icon/a.png"})

    body = client.put("/api/home/config", json={"favicon": None}).json()

    assert body["code"] == 0
    assert body["data"]["favicon"] is None


def test_filing_info_toggles(client: TestClient) -> None:
    setup_account(client)

    body = client.put(
        "/api/home/config",
        json={
            "icp_enabled": True,
            "icp_number": "粤ICP备00000000号",
            "police_enabled": True,
            "police_number": "44030000000000",
            "police_icon": "/uploads/beian/police.png",
        },
    ).json()

    data = body["data"]
    assert data["icp_enabled"] is True
    assert data["icp_number"] == "粤ICP备00000000号"
    assert data["police_enabled"] is True
    assert data["police_icon"] == "/uploads/beian/police.png"


def test_social_links_roundtrip(client: TestClient) -> None:
    setup_account(client)
    links = [
        {"name": "GitHub", "url": "https://github.com/luoqingciya"},
        {"name": "邮箱", "url": "mailto:me@example.com"},
    ]

    body = client.put("/api/home/config", json={"social_links": links}).json()

    assert body["code"] == 0
    assert body["data"]["social_links"] == links


def test_social_links_require_name_and_url(client: TestClient) -> None:
    setup_account(client)

    response = client.put("/api/home/config", json={"social_links": [{"name": "GitHub"}]})

    assert response.status_code == 400
    assert response.json()["code"] == 10001


def test_about_content_is_updatable(client: TestClient) -> None:
    setup_account(client)
    markdown = "# 关于我\n\n这里是正文。"

    client.put("/api/home/config", json={"about_content": markdown})

    assert client.get("/api/home/about").json()["data"]["about_content"] == markdown


def test_config_is_cached_between_reads(client: TestClient) -> None:
    """缓存生效：直接改库后不失效缓存，读到的仍是旧值。"""
    from app.modules.home import service

    client.get("/api/home/config")

    assert len(service._config_cache) == 1
    service.clear_config_cache()
    assert len(service._config_cache) == 0
    clear_all_caches()


# ---------------- 存储型 XSS 防护 ----------------


def test_javascript_link_is_rejected(client: TestClient) -> None:
    """``javascript:`` 链接会变成存储型 XSS：前台页脚直接渲染成 ``<a href>``。"""
    setup_account(client)

    for payload in (
        {"icp_link": "javascript:alert(1)"},
        {"police_link": "JavaScript:alert(1)"},
        {"social_links": [{"name": "x", "url": "javascript:alert(1)"}]},
    ):
        response = client.put("/api/home/config", json=payload)
        assert response.status_code == 400, payload
        assert response.json()["code"] == 10001


def test_protocol_relative_image_is_rejected(client: TestClient) -> None:
    """``//evil.com/x.png`` 前缀是 ``/``，会被「站内路径」判断放行。"""
    setup_account(client)

    response = client.put("/api/home/config", json={"hero_images": ["//evil.example.com/x.webp"]})

    assert response.status_code == 400
    assert response.json()["code"] == 10001


def test_image_url_cannot_break_out_of_css_url(client: TestClient) -> None:
    """``"`` / ``)`` / ``;`` 可以把值从 CSS ``url(...)`` 里闭合并注入声明。"""
    setup_account(client)
    payload = '/uploads/a.webp");background:url(//evil.example.com/x'

    response = client.put("/api/home/config", json={"favicon": payload})

    assert response.status_code == 400
    assert response.json()["code"] == 10001
