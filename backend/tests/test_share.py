"""生活分享：时间线、CRUD 与边界校验（规划书第九章）。"""

from __future__ import annotations

from fastapi.testclient import TestClient

from tests.auth_helpers import setup_account

SHARES = "/api/share/shares"
ADMIN_SHARES = "/api/share/admin/shares"


def _create(client: TestClient, **overrides: object) -> dict:
    payload: dict[str, object] = {"content": "今天天气不错。"}
    payload.update(overrides)
    response = client.post(ADMIN_SHARES, json=payload)
    assert response.status_code == 201, response.text
    return response.json()["data"]


# ---------------- 公开时间线 ----------------


def test_timeline_is_public_and_starts_empty(client: TestClient) -> None:
    body = client.get(SHARES).json()

    assert body["code"] == 0
    assert body["data"]["total"] == 0
    assert body["data"]["items"] == []


def test_timeline_returns_created_share(client: TestClient) -> None:
    setup_account(client)
    _create(client, content="第一条动态", mood="开心")

    body = client.get(SHARES).json()["data"]

    assert body["total"] == 1
    item = body["items"][0]
    assert item["content"] == "第一条动态"
    assert item["mood"] == "开心"
    assert item["images"] == []
    assert item["created_at"].endswith("Z")


def test_timeline_is_newest_first(client: TestClient) -> None:
    setup_account(client)
    for index in range(3):
        _create(client, content=f"第 {index} 条")

    items = client.get(SHARES).json()["data"]["items"]

    assert [item["content"] for item in items] == ["第 2 条", "第 1 条", "第 0 条"]


def test_timeline_pagination(client: TestClient) -> None:
    setup_account(client)
    for index in range(3):
        _create(client, content=f"第 {index} 条")

    body = client.get(SHARES, params={"page": 1, "page_size": 2}).json()["data"]

    assert body["total"] == 3
    assert len(body["items"]) == 2
    assert body["page_size"] == 2


def test_timeline_filters_by_mood(client: TestClient) -> None:
    setup_account(client)
    _create(client, content="第一条", mood="开心")
    _create(client, content="第二条", mood="平静")
    _create(client, content="第三条")
    _create(client, content="第四条", mood="开心")

    body = client.get(SHARES, params={"mood": "开心"}).json()["data"]

    assert body["total"] == 2
    assert [item["content"] for item in body["items"]] == ["第四条", "第一条"]


def test_get_single_share(client: TestClient) -> None:
    setup_account(client)
    created = _create(client, content="单条读取")

    body = client.get(f"{SHARES}/{created['id']}").json()

    assert body["code"] == 0
    assert body["data"]["content"] == "单条读取"


def test_get_missing_share_returns_404(client: TestClient) -> None:
    response = client.get(f"{SHARES}/999999")

    assert response.status_code == 404
    assert response.json()["code"] == 31001


# ---------------- 鉴权 ----------------


def test_create_requires_authentication(client: TestClient) -> None:
    response = client.post(ADMIN_SHARES, json={"content": "未登录"})

    assert response.status_code == 401
    assert response.json()["code"] == 20000


def test_update_requires_authentication(client: TestClient) -> None:
    assert client.patch(f"{ADMIN_SHARES}/1", json={"content": "x"}).status_code == 401


def test_delete_requires_authentication(client: TestClient) -> None:
    assert client.delete(f"{ADMIN_SHARES}/1").status_code == 401


# ---------------- 创建校验 ----------------


def test_create_with_images_only(client: TestClient) -> None:
    setup_account(client)

    share = _create(client, content="", images=["/uploads/share/2026/10/a.webp"])

    assert share["images"] == ["/uploads/share/2026/10/a.webp"]


def test_create_with_content_only(client: TestClient) -> None:
    setup_account(client)

    share = _create(client, content="只有文字")

    assert share["content"] == "只有文字"


def test_create_without_content_and_images_is_rejected(client: TestClient) -> None:
    setup_account(client)

    response = client.post(ADMIN_SHARES, json={"content": "   ", "images": []})

    assert response.status_code == 400
    assert response.json()["code"] == 10001


def test_create_rejects_invalid_image_url(client: TestClient) -> None:
    setup_account(client)

    response = client.post(ADMIN_SHARES, json={"content": "x", "images": ["not-a-url"]})

    assert response.status_code == 400
    assert response.json()["code"] == 10001


def test_create_rejects_too_many_images(client: TestClient) -> None:
    setup_account(client)
    images = [f"/uploads/share/a{index}.webp" for index in range(10)]

    response = client.post(ADMIN_SHARES, json={"content": "x", "images": images})

    assert response.status_code == 400
    assert response.json()["code"] == 10001


def test_content_is_trimmed(client: TestClient) -> None:
    setup_account(client)

    share = _create(client, content="  前后有空白  ")

    assert share["content"] == "前后有空白"


def test_long_content_is_accepted(client: TestClient) -> None:
    """500 字是前端提示阈值，不是后端硬限制（规划书 9.5）。"""
    setup_account(client)

    share = _create(client, content="字" * 600)

    assert len(share["content"]) == 600


# ---------------- 更新与删除 ----------------


def test_partial_update(client: TestClient) -> None:
    setup_account(client)
    created = _create(client, content="原标题", mood="平静")

    body = client.patch(f"{ADMIN_SHARES}/{created['id']}", json={"content": "改过的内容"}).json()

    assert body["data"]["content"] == "改过的内容"
    assert body["data"]["mood"] == "平静"


def test_update_rejects_empty_payload(client: TestClient) -> None:
    setup_account(client)
    created = _create(client)

    response = client.patch(f"{ADMIN_SHARES}/{created['id']}", json={})

    assert response.status_code == 400
    assert response.json()["code"] == 10001


def test_update_cannot_clear_everything(client: TestClient) -> None:
    setup_account(client)
    created = _create(client, content="有内容")

    response = client.patch(f"{ADMIN_SHARES}/{created['id']}", json={"content": ""})

    assert response.status_code == 400
    assert "至少填写一项" in response.json()["message"]


def test_update_missing_share_returns_404(client: TestClient) -> None:
    setup_account(client)

    response = client.patch(f"{ADMIN_SHARES}/999999", json={"content": "x"})

    assert response.status_code == 404
    assert response.json()["code"] == 31001


def test_delete_share(client: TestClient) -> None:
    setup_account(client)
    created = _create(client)

    assert client.delete(f"{ADMIN_SHARES}/{created['id']}").json()["code"] == 0

    assert client.get(f"{SHARES}/{created['id']}").status_code == 404
    assert client.get(SHARES).json()["data"]["total"] == 0


# ---------------- 边界固化（规划书 9.3 / 9.5） ----------------


def test_shares_are_not_in_sitemap_or_feed(client: TestClient) -> None:
    """公开时间线可以被索引，单条动态不生成独立网址或 RSS 条目。"""
    setup_account(client)
    before = client.get("/sitemap.xml")
    assert before.status_code == 200
    assert "/share/</loc>" in before.text
    _create(client, content="这条动态不应出现在 sitemap 或 feed 中")

    sitemap = client.get("/sitemap.xml")
    assert sitemap.status_code == 200
    assert sitemap.text == before.text
    feed = client.get("/feed.xml")
    assert feed.status_code == 200
    assert "这条动态" not in feed.text
    assert "<item>" not in feed.text
