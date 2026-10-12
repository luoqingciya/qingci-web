"""分类、标签与归档（规划书 5.3 / 8.3）。"""

from __future__ import annotations

import re
from datetime import datetime

from fastapi.testclient import TestClient
from sqlalchemy import select
from sqlalchemy.ext.asyncio import AsyncSession

from app.core.utils import utc_now_naive
from app.modules.blog.models import Post
from tests.auth_helpers import setup_account

CHINESE_FALLBACK = re.compile(r"^(category|tag)-[0-9a-f]{6}$")


def _create_post(client: TestClient, **overrides: object) -> dict:
    payload: dict[str, object] = {"title": "文章", "content": "正文"}
    payload.update(overrides)
    response = client.post("/api/blog/admin/posts", json=payload)
    assert response.status_code == 201, response.text
    return response.json()["data"]


def _publish(client: TestClient, post_id: int) -> dict:
    return client.post(f"/api/blog/admin/posts/{post_id}/publish", json={"status": 1}).json()[
        "data"
    ]


# ---------------- 分类 ----------------


def test_create_category_requires_authentication(client: TestClient) -> None:
    assert client.post("/api/blog/admin/categories", json={"name": "随笔"}).status_code == 401


def test_create_category_with_ascii_name_generates_slug(client: TestClient) -> None:
    setup_account(client)

    body = client.post("/api/blog/admin/categories", json={"name": "Tech Notes"}).json()

    assert body["code"] == 0
    assert body["data"]["slug"] == "tech-notes"


def test_create_category_with_chinese_name_falls_back(client: TestClient) -> None:
    setup_account(client)

    body = client.post("/api/blog/admin/categories", json={"name": "随笔"}).json()

    assert CHINESE_FALLBACK.match(body["data"]["slug"]), body["data"]["slug"]


def test_duplicate_category_slug_is_rejected(client: TestClient) -> None:
    setup_account(client)
    client.post("/api/blog/admin/categories", json={"name": "Tech", "slug": "tech"})

    response = client.post("/api/blog/admin/categories", json={"name": "Tech2", "slug": "tech"})

    assert response.status_code == 409
    assert response.json()["code"] == 30005


def test_list_categories_is_public(client: TestClient) -> None:
    setup_account(client)
    client.post("/api/blog/admin/categories", json={"name": "Tech", "slug": "tech"})

    body = client.get("/api/blog/categories").json()

    assert body["code"] == 0
    assert [item["slug"] for item in body["data"]] == ["tech"]


# ---------------- 标签 ----------------


def test_create_tag_and_list(client: TestClient) -> None:
    setup_account(client)

    created = client.post("/api/blog/admin/tags", json={"name": "Python", "slug": "python"}).json()
    assert created["code"] == 0

    body = client.get("/api/blog/tags").json()
    assert [item["slug"] for item in body["data"]] == ["python"]


def test_duplicate_tag_slug_is_rejected(client: TestClient) -> None:
    setup_account(client)
    client.post("/api/blog/admin/tags", json={"name": "Python", "slug": "python"})

    response = client.post("/api/blog/admin/tags", json={"name": "Python2", "slug": "python"})

    assert response.status_code == 409
    assert response.json()["code"] == 30006


# ---------------- 与文章的关联 ----------------


def test_post_carries_category_and_tags(client: TestClient) -> None:
    setup_account(client)
    category = client.post(
        "/api/blog/admin/categories", json={"name": "Tech", "slug": "tech"}
    ).json()["data"]
    tag = client.post("/api/blog/admin/tags", json={"name": "Python", "slug": "python"}).json()[
        "data"
    ]

    post = _create_post(client, category_id=category["id"], tag_ids=[tag["id"]])

    assert post["category"]["slug"] == "tech"
    assert [item["slug"] for item in post["tags"]] == ["python"]


def test_tags_can_be_replaced(client: TestClient) -> None:
    setup_account(client)
    first = client.post("/api/blog/admin/tags", json={"name": "A", "slug": "a"}).json()["data"]
    second = client.post("/api/blog/admin/tags", json={"name": "B", "slug": "b"}).json()["data"]
    post = _create_post(client, tag_ids=[first["id"]])

    updated = client.patch(
        f"/api/blog/admin/posts/{post['id']}", json={"tag_ids": [second["id"]]}
    ).json()["data"]

    assert [item["slug"] for item in updated["tags"]] == ["b"]


def test_tags_can_be_cleared(client: TestClient) -> None:
    setup_account(client)
    tag = client.post("/api/blog/admin/tags", json={"name": "A", "slug": "a"}).json()["data"]
    post = _create_post(client, tag_ids=[tag["id"]])

    updated = client.patch(f"/api/blog/admin/posts/{post['id']}", json={"tag_ids": []}).json()[
        "data"
    ]

    assert updated["tags"] == []


def test_filter_by_category_slug(client: TestClient) -> None:
    setup_account(client)
    tech = client.post("/api/blog/admin/categories", json={"name": "Tech", "slug": "tech"}).json()[
        "data"
    ]
    other = client.post("/api/blog/admin/categories", json={"name": "Life", "slug": "life"}).json()[
        "data"
    ]
    _publish(client, _create_post(client, slug="a", category_id=tech["id"])["id"])
    _publish(client, _create_post(client, slug="b", category_id=other["id"])["id"])

    body = client.get("/api/blog/posts", params={"category": "tech"}).json()["data"]

    assert body["total"] == 1
    assert body["items"][0]["slug"] == "a"


def test_filter_by_unknown_category_returns_404(client: TestClient) -> None:
    setup_account(client)

    response = client.get("/api/blog/posts", params={"category": "nope"})

    assert response.status_code == 404
    assert response.json()["code"] == 30003


def test_filter_by_tag_slug(client: TestClient) -> None:
    setup_account(client)
    tag = client.post("/api/blog/admin/tags", json={"name": "Python", "slug": "python"}).json()[
        "data"
    ]
    _publish(client, _create_post(client, slug="a", tag_ids=[tag["id"]])["id"])
    _publish(client, _create_post(client, slug="b")["id"])

    body = client.get("/api/blog/posts", params={"tag": "python"}).json()["data"]

    assert body["total"] == 1
    assert body["items"][0]["slug"] == "a"


# ---------------- 归档 ----------------


async def test_archive_groups_by_year(client: TestClient, db: AsyncSession) -> None:
    setup_account(client)
    _publish(client, _create_post(client, slug="a")["id"])
    _publish(client, _create_post(client, slug="b")["id"])

    # 把其中一篇改到去年，验证按年分组
    posts = (await db.execute(select(Post).order_by(Post.id))).scalars().all()
    last_year = utc_now_naive().year - 1
    posts[0].published_at = datetime(last_year, 5, 1)
    await db.commit()

    body = client.get("/api/blog/archive").json()["data"]

    counts = {item["year"]: item["total"] for item in body}
    assert counts[last_year] == 1
    assert counts[utc_now_naive().year] == 1


async def test_archive_year_lists_posts(client: TestClient, db: AsyncSession) -> None:
    setup_account(client)
    _publish(client, _create_post(client, slug="a", title="旧文章")["id"])

    posts = (await db.execute(select(Post))).scalars().all()
    target_year = utc_now_naive().year - 2
    posts[0].published_at = datetime(target_year, 3, 9)
    await db.commit()

    body = client.get(f"/api/blog/archive/{target_year}").json()

    assert body["code"] == 0
    assert [item["title"] for item in body["data"]] == ["旧文章"]
    assert client.get("/api/blog/archive/1999").json()["data"] == []
