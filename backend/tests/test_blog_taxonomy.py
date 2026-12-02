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
    # 名称转换 + 短随机 token
    assert re.fullmatch(r"tech-notes-[0-9a-f]{6}", body["data"]["slug"]), body["data"]["slug"]


def test_create_category_with_chinese_name_falls_back(client: TestClient) -> None:
    setup_account(client)

    body = client.post("/api/blog/admin/categories", json={"name": "随笔"}).json()

    # 中文名转拼音：sui-bi + 短随机 token
    assert re.fullmatch(r"sui-bi-[0-9a-f]{6}", body["data"]["slug"]), body["data"]["slug"]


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


async def test_archive_grouped_returns_all_years(client: TestClient, db: AsyncSession) -> None:
    """一次拿到全部年份的文章——归档页默认全部展开，不能逐年发请求。"""
    setup_account(client)
    _publish(client, _create_post(client, slug="new", title="今年的")["id"])
    _publish(client, _create_post(client, slug="old", title="前年的")["id"])

    rows = (await db.execute(select(Post).order_by(Post.id))).scalars().all()
    this_year = utc_now_naive().year
    rows[1].published_at = datetime(this_year - 2, 5, 20)
    await db.commit()

    body = client.get("/api/blog/archive/all").json()

    assert body["code"] == 0
    assert [item["year"] for item in body["data"]] == [this_year, this_year - 2]
    assert [item["total"] for item in body["data"]] == [1, 1]
    # 每篇只带这三个字段：归档页不显示摘要/封面/分类标签，多带会让响应大好几倍
    assert set(body["data"][0]["posts"][0]) == {"slug", "title", "published_at"}


def test_archive_grouped_excludes_drafts(client: TestClient) -> None:
    setup_account(client)
    _create_post(client, slug="draft", title="草稿")  # 建了但不发布
    _publish(client, _create_post(client, slug="live", title="已发布")["id"])

    body = client.get("/api/blog/archive/all").json()

    titles = [post["title"] for item in body["data"] for post in item["posts"]]
    assert titles == ["已发布"]


def test_archive_all_is_not_shadowed_by_year_route(client: TestClient) -> None:
    """`/archive/all` 必须注册在 `/archive/{year}` 之前。

    反过来的话 FastAPI 会先命中 `/archive/{year}`，把 `"all"` 当 int 解析失败 → 422。
    """
    setup_account(client)

    response = client.get("/api/blog/archive/all")

    assert response.status_code == 200
    assert response.json()["code"] == 0


# ---------------- 同名创建是幂等的 ----------------


def test_duplicate_category_name_returns_existing(client: TestClient) -> None:
    """同名分类不新建，直接返回已有的那个。

    此前唯一约束只在 slug 上，而 slug 由名称推导（中文名随机兜底、英文名冲突时
    自动加后缀），所以「新建一个已存在的分类」永远成功——列表里出现两个同名项，
    用户不知道该勾哪个。
    """
    setup_account(client)
    first = client.post("/api/blog/admin/categories", json={"name": "随笔"}).json()["data"]

    second = client.post("/api/blog/admin/categories", json={"name": "随笔"}).json()["data"]

    assert second["id"] == first["id"]
    assert len(client.get("/api/blog/categories").json()["data"]) == 1


def test_duplicate_category_name_ignores_case_and_spaces(client: TestClient) -> None:
    setup_account(client)
    first = client.post("/api/blog/admin/categories", json={"name": "Tech"}).json()["data"]

    second = client.post("/api/blog/admin/categories", json={"name": "  tech  "}).json()["data"]

    assert second["id"] == first["id"]
    assert len(client.get("/api/blog/categories").json()["data"]) == 1


def test_duplicate_tag_name_returns_existing(client: TestClient) -> None:
    setup_account(client)
    first = client.post("/api/blog/admin/tags", json={"name": "python"}).json()["data"]

    second = client.post("/api/blog/admin/tags", json={"name": "Python"}).json()["data"]

    assert second["id"] == first["id"]
    assert len(client.get("/api/blog/tags").json()["data"]) == 1


# ---------------- 改名 ----------------


def test_rename_tag_keeps_slug(client: TestClient) -> None:
    """改名**不动** slug：slug 在 URL 里，跟着改会让已发出的链接全部 404。"""
    setup_account(client)
    tag = client.post("/api/blog/admin/tags", json={"name": "Python", "slug": "python"}).json()[
        "data"
    ]

    updated = client.patch(
        f"/api/blog/admin/tags/{tag['id']}", json={"name": "Python 笔记"}
    ).json()["data"]

    assert updated["name"] == "Python 笔记"
    assert updated["slug"] == "python"


def test_rename_tag_can_change_slug_explicitly(client: TestClient) -> None:
    setup_account(client)
    tag = client.post("/api/blog/admin/tags", json={"name": "Python", "slug": "python"}).json()[
        "data"
    ]

    updated = client.patch(f"/api/blog/admin/tags/{tag['id']}", json={"slug": "py"}).json()["data"]

    assert updated["slug"] == "py"
    assert updated["name"] == "Python"


def test_rename_tag_to_existing_name_is_rejected(client: TestClient) -> None:
    """撞已有名字报错，而不是静默合并——合并会牵动文章关联，必须用户显式确认。"""
    setup_account(client)
    client.post("/api/blog/admin/tags", json={"name": "Python"})
    other = client.post("/api/blog/admin/tags", json={"name": "Rust"}).json()["data"]

    response = client.patch(f"/api/blog/admin/tags/{other['id']}", json={"name": "python"})

    assert response.status_code == 409
    assert response.json()["code"] == 30010


def test_rename_tag_to_own_name_is_allowed(client: TestClient) -> None:
    """改成自己原本的名字不算冲突（否则前端提交整份表单时会莫名其妙失败）。"""
    setup_account(client)
    tag = client.post("/api/blog/admin/tags", json={"name": "Python"}).json()["data"]

    response = client.patch(f"/api/blog/admin/tags/{tag['id']}", json={"name": "Python"})

    assert response.status_code == 200
    assert response.json()["code"] == 0


def test_rename_without_fields_is_rejected(client: TestClient) -> None:
    setup_account(client)
    tag = client.post("/api/blog/admin/tags", json={"name": "Python"}).json()["data"]

    response = client.patch(f"/api/blog/admin/tags/{tag['id']}", json={})

    assert response.status_code == 400
    assert response.json()["code"] == 10001


def test_rename_unknown_tag_returns_404(client: TestClient) -> None:
    setup_account(client)

    response = client.patch("/api/blog/admin/tags/999999", json={"name": "x"})

    assert response.status_code == 404
    assert response.json()["code"] == 30004


# ---------------- 删除 ----------------


def test_delete_unused_tag(client: TestClient) -> None:
    setup_account(client)
    tag = client.post("/api/blog/admin/tags", json={"name": "临时"}).json()["data"]

    assert client.delete(f"/api/blog/admin/tags/{tag['id']}").json()["code"] == 0
    assert client.get("/api/blog/tags").json()["data"] == []


def test_delete_tag_in_use_requires_force(client: TestClient) -> None:
    """被文章使用时先 409 并带数量，带 force 才真删——避免误点一次清掉几十篇文章的标签。"""
    setup_account(client)
    tag = client.post("/api/blog/admin/tags", json={"name": "Python"}).json()["data"]
    post = _create_post(client, title="带标签的文章", tag_ids=[tag["id"]])

    blocked = client.delete(f"/api/blog/admin/tags/{tag['id']}")

    assert blocked.status_code == 409
    assert blocked.json()["code"] == 30008
    assert "1 篇" in blocked.json()["message"]

    assert client.delete(f"/api/blog/admin/tags/{tag['id']}?force=true").json()["code"] == 0
    # 关联行由 post_tags 的外键 CASCADE 清理：文章的标签里不再有它
    detail = client.get(f"/api/blog/admin/posts/{post['id']}").json()["data"]
    assert detail["tags"] == []


def test_delete_category_detaches_posts(client: TestClient) -> None:
    """删除分类后文章变「未分类」（外键 ON DELETE SET NULL），而不是级联删文章。"""
    setup_account(client)
    category = client.post("/api/blog/admin/categories", json={"name": "随笔"}).json()["data"]
    post = _create_post(client, title="文章", category_id=category["id"])

    blocked = client.delete(f"/api/blog/admin/categories/{category['id']}")
    assert blocked.status_code == 409
    assert blocked.json()["code"] == 30007

    assert (
        client.delete(f"/api/blog/admin/categories/{category['id']}?force=true").json()["code"] == 0
    )

    detail = client.get(f"/api/blog/admin/posts/{post['id']}").json()["data"]
    assert detail["category"] is None
    # 文章本身还在
    assert detail["title"] == "文章"


# ---------------- 合并 ----------------


def test_merge_tag_moves_posts_and_removes_source(client: TestClient) -> None:
    """合并要把关联整体转移，且「两边都打过」的文章不能留下重复关联。

    ``post_tags`` 的主键是 ``(post_id, tag_id)``——直接 UPDATE 会让那篇文章产生
    两行相同主键，撞主键报错。所以实现里先删掉交集再改指。
    """
    setup_account(client)
    source = client.post("/api/blog/admin/tags", json={"name": "Vue3"}).json()["data"]
    target = client.post("/api/blog/admin/tags", json={"name": "Vue"}).json()["data"]
    only_source = _create_post(client, title="只打源标签", tag_ids=[source["id"]])
    only_target = _create_post(client, title="只打目标标签", tag_ids=[target["id"]])
    both = _create_post(client, title="两个都打", tag_ids=[source["id"], target["id"]])

    result = client.post(
        f"/api/blog/admin/tags/{source['id']}/merge", json={"target_id": target["id"]}
    )

    assert result.json()["code"] == 0

    tags = {item["id"]: item for item in client.get("/api/blog/admin/tags").json()["data"]}
    assert source["id"] not in tags
    assert tags[target["id"]]["post_count"] == 3

    for post in (only_source, only_target, both):
        detail = client.get(f"/api/blog/admin/posts/{post['id']}").json()["data"]
        assert [tag["name"] for tag in detail["tags"]] == ["Vue"]


def test_merge_tag_into_itself_is_rejected(client: TestClient) -> None:
    setup_account(client)
    tag = client.post("/api/blog/admin/tags", json={"name": "Vue"}).json()["data"]

    response = client.post(f"/api/blog/admin/tags/{tag['id']}/merge", json={"target_id": tag["id"]})

    assert response.status_code == 400
    assert response.json()["code"] == 10001


def test_merge_into_unknown_tag_returns_404(client: TestClient) -> None:
    setup_account(client)
    tag = client.post("/api/blog/admin/tags", json={"name": "Vue"}).json()["data"]

    response = client.post(f"/api/blog/admin/tags/{tag['id']}/merge", json={"target_id": 999999})

    assert response.status_code == 404
    assert response.json()["code"] == 30004


# ---------------- 管理列表 ----------------


def test_admin_tag_list_includes_post_count(client: TestClient) -> None:
    """管理页要显示「被几篇文章使用」——一次聚合查询，不是逐行查。"""
    setup_account(client)
    tag = client.post("/api/blog/admin/tags", json={"name": "Python"}).json()["data"]
    client.post("/api/blog/admin/tags", json={"name": "未被使用"})
    _create_post(client, title="文章", tag_ids=[tag["id"]])

    rows = client.get("/api/blog/admin/tags").json()["data"]

    # 用字典比较，不依赖排序（中文的 collation 顺序不稳定）
    assert {item["name"]: item["post_count"] for item in rows} == {
        "Python": 1,
        "未被使用": 0,
    }


def test_admin_category_list_includes_post_count(client: TestClient) -> None:
    setup_account(client)
    category = client.post("/api/blog/admin/categories", json={"name": "随笔"}).json()["data"]
    client.post("/api/blog/admin/categories", json={"name": "未使用"})
    _create_post(client, title="文章", category_id=category["id"])

    rows = client.get("/api/blog/admin/categories").json()["data"]

    assert {item["name"]: item["post_count"] for item in rows} == {"未使用": 0, "随笔": 1}


def test_taxonomy_admin_endpoints_require_authentication(client: TestClient) -> None:
    assert client.get("/api/blog/admin/tags").status_code == 401
    assert client.get("/api/blog/admin/categories").status_code == 401
    assert client.delete("/api/blog/admin/tags/1").status_code == 401
    assert client.patch("/api/blog/admin/categories/1", json={"name": "x"}).status_code == 401
