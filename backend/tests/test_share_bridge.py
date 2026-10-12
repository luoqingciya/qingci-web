"""分享与博客的双向桥接（规划书 9.7）。

- 分享 → 博客草稿：``POST /api/blog/admin/posts/from-share``
- 博客 → 分享：发布时带 ``auto_share=true``
"""

from __future__ import annotations

from fastapi.testclient import TestClient

from tests.auth_helpers import setup_account

SHARES = "/api/share/shares"
ADMIN_SHARES = "/api/share/admin/shares"
ADMIN_POSTS = "/api/blog/admin/posts"


def _create_share(client: TestClient, **overrides: object) -> dict:
    payload: dict[str, object] = {"content": "分享的正文"}
    payload.update(overrides)
    response = client.post(ADMIN_SHARES, json=payload)
    assert response.status_code == 201, response.text
    return response.json()["data"]


def _create_post(client: TestClient, **overrides: object) -> dict:
    payload: dict[str, object] = {"title": "一篇文章", "content": "正文"}
    payload.update(overrides)
    response = client.post(ADMIN_POSTS, json=payload)
    assert response.status_code == 201, response.text
    return response.json()["data"]


def _publish(client: TestClient, post_id: int, *, auto_share: bool = False) -> dict:
    response = client.post(
        f"{ADMIN_POSTS}/{post_id}/publish",
        json={"status": 1, "auto_share": auto_share},
    )
    assert response.json()["code"] == 0, response.text
    return response.json()["data"]


# ---------------- 分享 → 博客草稿 ----------------


def test_from_share_requires_authentication(client: TestClient) -> None:
    response = client.post(f"{ADMIN_POSTS}/from-share", json={"share_id": 1, "title": "标题"})

    assert response.status_code == 401
    assert response.json()["code"] == 20000


def test_from_share_creates_draft_with_content(client: TestClient) -> None:
    setup_account(client)
    share = _create_share(client, content="这是动态的正文")

    body = client.post(
        f"{ADMIN_POSTS}/from-share", json={"share_id": share["id"], "title": "由动态转来的文章"}
    ).json()

    assert body["code"] == 0
    post = body["data"]
    assert post["status"] == 0  # 草稿
    assert post["title"] == "由动态转来的文章"
    assert post["content"] == "这是动态的正文"
    assert post["published_at"] is None


def test_from_share_appends_images_as_markdown(client: TestClient) -> None:
    setup_account(client)
    share = _create_share(
        client,
        content="带图动态",
        images=["/uploads/share/2026/10/a.webp", "/uploads/share/2026/10/b.webp"],
    )

    post = client.post(
        f"{ADMIN_POSTS}/from-share", json={"share_id": share["id"], "title": "带图文章"}
    ).json()["data"]

    assert "带图动态" in post["content"]
    assert "![图片](/uploads/share/2026/10/a.webp)" in post["content"]
    assert "![图片](/uploads/share/2026/10/b.webp)" in post["content"]


def test_from_share_derives_summary(client: TestClient) -> None:
    setup_account(client)
    share = _create_share(client, content="摘要应当从这段动态正文中自动提取出来")

    post = client.post(
        f"{ADMIN_POSTS}/from-share", json={"share_id": share["id"], "title": "摘要测试"}
    ).json()["data"]

    assert post["summary"]
    assert "自动提取" in post["summary"]


def test_from_share_keeps_taxonomy(client: TestClient) -> None:
    setup_account(client)
    share = _create_share(client)
    category = client.post(
        "/api/blog/admin/categories", json={"name": "随笔", "slug": "essay"}
    ).json()["data"]
    tag = client.post("/api/blog/admin/tags", json={"name": "日常", "slug": "daily"}).json()["data"]

    post = client.post(
        f"{ADMIN_POSTS}/from-share",
        json={
            "share_id": share["id"],
            "title": "带分类的草稿",
            "category_id": category["id"],
            "tag_ids": [tag["id"]],
        },
    ).json()["data"]

    assert post["category"]["slug"] == "essay"
    assert [item["slug"] for item in post["tags"]] == ["daily"]


def test_from_share_does_not_delete_original(client: TestClient) -> None:
    setup_account(client)
    share = _create_share(client, content="原件应保留")

    client.post(f"{ADMIN_POSTS}/from-share", json={"share_id": share["id"], "title": "副本"})

    assert client.get(f"{SHARES}/{share['id']}").json()["data"]["content"] == "原件应保留"


def test_from_share_missing_share_returns_404(client: TestClient) -> None:
    setup_account(client)

    response = client.post(f"{ADMIN_POSTS}/from-share", json={"share_id": 999999, "title": "标题"})

    assert response.status_code == 404
    assert response.json()["code"] == 31001


# ---------------- 博客发布 → 自动分享 ----------------


def test_publish_without_auto_share_creates_no_share(client: TestClient) -> None:
    setup_account(client)
    post = _create_post(client)

    _publish(client, post["id"])

    assert client.get(SHARES).json()["data"]["total"] == 0


def test_publish_with_auto_share_creates_share(client: TestClient) -> None:
    setup_account(client)
    post = _create_post(client, title="我的新文章")

    _publish(client, post["id"], auto_share=True)

    body = client.get(SHARES).json()["data"]
    assert body["total"] == 1
    content = body["items"][0]["content"]
    assert "我的新文章" in content
    # 应包含文章链接
    assert post["slug"] in content


def test_auto_share_only_fires_on_first_publish(client: TestClient) -> None:
    """重复发布不应反复刷屏。"""
    setup_account(client)
    post = _create_post(client, title="重复发布测试")
    _publish(client, post["id"], auto_share=True)

    # 转草稿后再发布，不应再产生新分享
    client.post(f"{ADMIN_POSTS}/{post['id']}/publish", json={"status": 0})
    _publish(client, post["id"], auto_share=True)

    assert client.get(SHARES).json()["data"]["total"] == 1


def test_auto_share_not_created_when_unpublishing(client: TestClient) -> None:
    setup_account(client)
    post = _create_post(client)
    _publish(client, post["id"])

    client.post(f"{ADMIN_POSTS}/{post['id']}/publish", json={"status": 0, "auto_share": True})

    assert client.get(SHARES).json()["data"]["total"] == 0
