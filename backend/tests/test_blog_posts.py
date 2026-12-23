"""博客文章 CRUD、草稿可见性与列表过滤（规划书第八章）。"""

from __future__ import annotations

import re
from datetime import UTC, datetime, timedelta

from fastapi.testclient import TestClient

from tests.auth_helpers import setup_account


def _create(client: TestClient, **overrides: object) -> dict:
    payload: dict[str, object] = {
        "title": "Hello World",
        "content": "# 标题\n\n这是正文内容。",
    }
    payload.update(overrides)
    response = client.post("/api/blog/admin/posts", json=payload)
    assert response.status_code == 201, response.text
    return response.json()["data"]


def _publish(client: TestClient, post_id: int, status: int = 1) -> dict:
    response = client.post(f"/api/blog/admin/posts/{post_id}/publish", json={"status": status})
    assert response.json()["code"] == 0, response.text
    return response.json()["data"]


# ---------------- 鉴权 ----------------


def test_create_requires_authentication(client: TestClient) -> None:
    response = client.post("/api/blog/admin/posts", json={"title": "x"})

    assert response.status_code == 401
    assert response.json()["code"] == 20000


def test_admin_list_requires_authentication(client: TestClient) -> None:
    assert client.get("/api/blog/admin/posts").status_code == 401


# ---------------- 创建与 slug ----------------


def test_new_post_is_created_as_draft(client: TestClient) -> None:
    setup_account(client)

    post = _create(client)

    assert post["status"] == 0
    assert post["published_at"] is None
    # 标题转换（英文原样）+ 短随机 token
    assert re.fullmatch(r"hello-world-[0-9a-f]{6}", post["slug"]), post["slug"]
    assert post["content"].startswith("# 标题")


def test_slug_is_generated_from_chinese_title(client: TestClient) -> None:
    setup_account(client)

    post = _create(client, title="我的第一篇博客")

    # 中文标题逐字转拼音，再接短随机 token
    assert re.fullmatch(r"wo-de-di-yi-pian-bo-ke-[0-9a-f]{6}", post["slug"]), post["slug"]


def test_explicit_slug_is_used(client: TestClient) -> None:
    setup_account(client)

    post = _create(client, slug="my-custom-slug")

    assert post["slug"] == "my-custom-slug"


def test_duplicate_slug_is_rejected(client: TestClient) -> None:
    setup_account(client)
    _create(client, slug="dup")

    response = client.post("/api/blog/admin/posts", json={"title": "another", "slug": "dup"})

    assert response.status_code == 409
    assert response.json()["code"] == 30002


def test_invalid_slug_format_is_rejected(client: TestClient) -> None:
    setup_account(client)

    response = client.post("/api/blog/admin/posts", json={"title": "x", "slug": "Bad Slug!"})

    assert response.status_code == 400
    assert response.json()["code"] == 10001


def test_summary_is_derived_from_content(client: TestClient) -> None:
    setup_account(client)

    post = _create(
        client,
        title="摘要测试",
        content="## 小标题\n\n![图](/uploads/a.webp) 正文里有 [链接](https://example.com) 和 `代码`。",
    )

    assert post["summary"]
    assert "小标题" in post["summary"]
    assert "链接" in post["summary"]
    # Markdown 标记与图片语法应被剥离
    assert "![" not in post["summary"]
    assert "##" not in post["summary"]
    assert "`" not in post["summary"]


def test_explicit_summary_is_kept(client: TestClient) -> None:
    setup_account(client)

    post = _create(client, summary="我自己写的摘要")

    assert post["summary"] == "我自己写的摘要"


# ---------------- 可见性 ----------------


def test_draft_is_hidden_from_public_list(client: TestClient) -> None:
    setup_account(client)
    _create(client, title="草稿文章")

    body = client.get("/api/blog/posts").json()

    assert body["data"]["total"] == 0
    assert body["data"]["items"] == []


def test_published_post_appears_in_public_list(client: TestClient) -> None:
    setup_account(client)
    post = _create(client, title="已发布文章")

    published = _publish(client, post["id"])

    assert published["status"] == 1
    assert published["published_at"] is not None

    body = client.get("/api/blog/posts").json()["data"]
    assert body["total"] == 1
    assert body["items"][0]["title"] == "已发布文章"


def test_draft_detail_is_not_publicly_visible(client: TestClient) -> None:
    setup_account(client)
    post = _create(client, title="草稿详情")

    response = client.get(f"/api/blog/posts/{post['slug']}")

    assert response.status_code == 404
    assert response.json()["code"] == 30001


def test_published_detail_is_publicly_visible(client: TestClient) -> None:
    setup_account(client)
    post = _create(client, title="公开详情")
    _publish(client, post["id"])

    body = client.get(f"/api/blog/posts/{post['slug']}").json()

    assert body["code"] == 0
    assert body["data"]["title"] == "公开详情"
    assert body["data"]["content"].startswith("# 标题")


def test_views_increment_on_public_detail(client: TestClient) -> None:
    """阅读数：公开详情每次访问 +1，响应返回含本次的新值。"""
    setup_account(client)
    post = _create(client, title="被阅读的文章")
    _publish(client, post["id"])

    first = client.get(f"/api/blog/posts/{post['slug']}").json()["data"]
    assert first["views"] == 1

    second = client.get(f"/api/blog/posts/{post['slug']}").json()["data"]
    assert second["views"] == 2


def test_views_not_counted_for_draft_and_admin_preview(client: TestClient) -> None:
    """草稿公开访问 404 不计数；后台编辑预览（带会话按 id 取）也不计数。"""
    setup_account(client)
    post = _create(client, title="草稿不计数")

    # 草稿对外 404
    assert client.get(f"/api/blog/posts/{post['slug']}").status_code == 404

    # 后台预览（按 id 取，携带会话）
    admin_view = client.get(f"/api/blog/admin/posts/{post['id']}").json()["data"]
    assert "views" not in admin_view


def test_unpublishing_keeps_original_published_at(client: TestClient) -> None:
    setup_account(client)
    post = _create(client)
    first = _publish(client, post["id"])

    back_to_draft = _publish(client, post["id"], status=0)

    assert back_to_draft["status"] == 0
    # 保留原始发布时间，便于再次发布时日期不跳变
    assert back_to_draft["published_at"] == first["published_at"]
    assert client.get(f"/api/blog/posts/{post['slug']}").status_code == 404


# ---------------- 更新与自动保存 ----------------


def test_partial_update_only_touches_given_fields(client: TestClient) -> None:
    setup_account(client)
    post = _create(client, title="原标题")

    body = client.patch(
        f"/api/blog/admin/posts/{post['id']}", json={"content": "自动保存的新正文"}
    ).json()

    assert body["code"] == 0
    assert body["data"]["title"] == "原标题"
    assert body["data"]["content"] == "自动保存的新正文"


def test_update_slug_conflict_is_rejected(client: TestClient) -> None:
    setup_account(client)
    first = _create(client, slug="first")
    _create(client, slug="second")

    response = client.patch(f"/api/blog/admin/posts/{first['id']}", json={"slug": "second"})

    assert response.status_code == 409
    assert response.json()["code"] == 30002


def test_update_missing_post_returns_404(client: TestClient) -> None:
    setup_account(client)

    response = client.patch("/api/blog/admin/posts/999999", json={"title": "x"})

    assert response.status_code == 404
    assert response.json()["code"] == 30001


def test_unknown_category_is_rejected(client: TestClient) -> None:
    setup_account(client)

    response = client.post("/api/blog/admin/posts", json={"title": "x", "category_id": 999999})

    assert response.status_code == 404
    assert response.json()["code"] == 30003


def test_unknown_tag_is_rejected(client: TestClient) -> None:
    setup_account(client)

    response = client.post("/api/blog/admin/posts", json={"title": "x", "tag_ids": [999999]})

    assert response.status_code == 404
    assert response.json()["code"] == 30004


# ---------------- 删除 ----------------


def test_delete_post(client: TestClient) -> None:
    setup_account(client)
    post = _create(client)

    assert client.delete(f"/api/blog/admin/posts/{post['id']}").json()["code"] == 0
    assert client.get(f"/api/blog/admin/posts/{post['id']}").status_code == 404


# ---------------- 列表过滤与分页 ----------------


def test_pagination(client: TestClient) -> None:
    setup_account(client)
    for index in range(3):
        created = _create(client, title=f"文章 {index}", slug=f"post-{index}")
        _publish(client, created["id"])

    body = client.get("/api/blog/posts", params={"page": 1, "page_size": 2}).json()["data"]

    assert body["total"] == 3
    assert len(body["items"]) == 2
    assert body["page"] == 1
    assert body["page_size"] == 2


def test_keyword_filters_by_title(client: TestClient) -> None:
    setup_account(client)
    for title, slug in (("FastAPI 入门", "a"), ("Vue 入门", "b")):
        created = _create(client, title=title, slug=slug)
        _publish(client, created["id"])

    body = client.get("/api/blog/posts", params={"keyword": "FastAPI"}).json()["data"]

    assert body["total"] == 1
    assert body["items"][0]["title"] == "FastAPI 入门"


def test_unknown_sort_field_falls_back(client: TestClient) -> None:
    setup_account(client)
    created = _create(client)
    _publish(client, created["id"])

    response = client.get("/api/blog/posts", params={"sort_by": "evil_column"})

    # 非白名单字段回退默认排序，不报错也不注入
    assert response.status_code == 200
    assert response.json()["code"] == 0


def test_admin_list_includes_drafts(client: TestClient) -> None:
    setup_account(client)
    _create(client, title="草稿", slug="draft-one")

    body = client.get("/api/blog/admin/posts").json()["data"]

    assert body["total"] == 1
    assert body["items"][0]["status"] == 0


# ---------------- 相邻文章 ----------------


def test_neighbor_posts_link_both_directions(client: TestClient) -> None:
    """中间那篇两个方向都有相邻：prev 是列表里上面那篇（更新），next 是下面那篇。"""
    setup_account(client)
    _publish(client, _create(client, title="第一篇")["id"])
    second = _publish(client, _create(client, title="第二篇")["id"])
    _publish(client, _create(client, title="第三篇")["id"])

    detail = client.get(f"/api/blog/posts/{second['slug']}").json()["data"]

    assert detail["prev"]["title"] == "第三篇"
    assert detail["next"]["title"] == "第一篇"
    # 跳转信息够用即可，不必带整篇
    assert set(detail["prev"]) == {"slug", "title"}


def test_neighbor_posts_are_none_at_the_edges(client: TestClient) -> None:
    """只有一篇时两个方向都没有相邻。"""
    setup_account(client)
    only = _publish(client, _create(client, title="唯一一篇")["id"])

    detail = client.get(f"/api/blog/posts/{only['slug']}").json()["data"]

    assert detail["prev"] is None
    assert detail["next"] is None


def test_drafts_are_not_neighbors(client: TestClient) -> None:
    """草稿不能出现在相邻文章里——读者点进去只会看到 404。"""
    setup_account(client)
    published = _publish(client, _create(client, title="已发布")["id"])
    _create(client, title="草稿", slug="a-draft")  # 不发布

    detail = client.get(f"/api/blog/posts/{published['slug']}").json()["data"]

    assert detail["prev"] is None
    assert detail["next"] is None


def test_neighbor_posts_break_ties_by_id(client: TestClient) -> None:
    """同一秒发布的多篇必须有确定的先后（MySQL DATETIME 不留微秒）。"""
    setup_account(client)
    for index in range(4):
        _publish(client, _create(client, title=f"第 {index} 篇")["id"])

    slugs = [item["slug"] for item in client.get("/api/blog/posts").json()["data"]["items"]]
    # 取列表第二篇，它的 prev/next 必须与列表顺序严格对应
    detail = client.get(f"/api/blog/posts/{slugs[1]}").json()["data"]

    assert detail["prev"]["slug"] == slugs[0]
    assert detail["next"]["slug"] == slugs[2]


# ---------------- 定时发布 ----------------


def _schedule(client: TestClient, post_id: int, offset_hours: int) -> dict:
    """把文章发布到「现在 ± offset_hours」。"""
    when = (datetime.now(UTC) + timedelta(hours=offset_hours)).isoformat()
    return client.post(
        f"/api/blog/admin/posts/{post_id}/publish",
        json={"status": 1, "published_at": when},
    ).json()["data"]


def test_future_publish_is_hidden_from_public(client: TestClient) -> None:
    """发布时间在未来的文章：后台看得到，公开看不到。"""
    setup_account(client)
    post = _create(client, title="预约发布")
    _schedule(client, post["id"], offset_hours=1)

    assert client.get("/api/blog/posts").json()["data"]["total"] == 0
    assert client.get("/api/blog/admin/posts").json()["data"]["total"] == 1
    # 直接访问详情也应当 404（不泄漏存在性）
    assert client.get(f"/api/blog/posts/{post['slug']}").status_code == 404


def test_past_publish_is_visible_immediately(client: TestClient) -> None:
    """发布时间设成过去：立刻可见（补发旧文）。"""
    setup_account(client)
    post = _create(client, title="补发旧文")
    _schedule(client, post["id"], offset_hours=-2)

    body = client.get("/api/blog/posts").json()["data"]

    assert body["total"] == 1
    assert client.get(f"/api/blog/posts/{post['slug']}").status_code == 200


def test_scheduled_post_is_excluded_from_archive_and_feed(client: TestClient) -> None:
    """归档与 RSS 也不能提前泄漏预约发布的文章。"""
    setup_account(client)
    _publish(client, _create(client, title="已发布")["id"])
    future = _create(client, title="预约中")
    _schedule(client, future["id"], offset_hours=1)

    archive = client.get("/api/blog/archive").json()["data"]
    assert sum(item["total"] for item in archive) == 1

    feed = client.get("/feed.xml").text
    assert "已发布" in feed
    assert "预约中" not in feed


def test_scheduled_post_can_be_cancelled_by_republishing(client: TestClient) -> None:
    """把发布时间改回过去即可「取消预约」，不需要额外接口。"""
    setup_account(client)
    post = _create(client, title="先约后改")
    _schedule(client, post["id"], offset_hours=2)
    assert client.get("/api/blog/posts").json()["data"]["total"] == 0

    _schedule(client, post["id"], offset_hours=-1)

    assert client.get("/api/blog/posts").json()["data"]["total"] == 1


# ---------------- 相关文章 ----------------


def _tag_ids(client: TestClient, names: list[str]) -> list[int]:
    """按名字拿标签 id（不存在则创建）。

    创建接口是**幂等**的：同名（忽略大小写）会返回已有标签，所以可以放心直接 POST。
    反过来说，幂等一旦被破坏，同一个名字会拿到不同 id——下面那些「按共同标签找
    相关文章」的用例就会失败，这条链路因此自带回归防护。
    """
    return [
        client.post("/api/blog/admin/tags", json={"name": name}).json()["data"]["id"]
        for name in names
    ]


def _tagged(client: TestClient, title: str, tags: list[str], *, publish: bool = True) -> dict:
    """建一篇带标签的文章。"""
    post = _create(client, title=title, tag_ids=_tag_ids(client, tags))
    if publish:
        _publish(client, post["id"])
    return post


def test_related_posts_ranked_by_shared_tags(client: TestClient) -> None:
    """共同标签多的排在前面；共同数相同时按发布时间倒序。"""
    setup_account(client)
    _tagged(client, "甲", ["python", "fastapi", "mysql"])
    _tagged(client, "乙", ["python", "fastapi"])  # 共同 2 个，且比甲晚发布
    _tagged(client, "丙", ["python"])  # 共同 1 个
    target = _tagged(client, "目标", ["python", "fastapi"])

    detail = client.get(f"/api/blog/posts/{target['slug']}").json()["data"]

    # 甲乙共同数都是 2，乙更晚 → 乙在前
    assert [item["title"] for item in detail["related"]] == ["乙", "甲", "丙"]


def test_related_posts_exclude_self_and_unrelated(client: TestClient) -> None:
    """自己不算相关；完全没有共同标签的文章也不推荐（不凑数）。"""
    setup_account(client)
    target = _tagged(client, "目标", ["python"])
    _tagged(client, "无关", ["摄影"])

    detail = client.get(f"/api/blog/posts/{target['slug']}").json()["data"]

    assert detail["related"] == []


def test_related_posts_exclude_scheduled(client: TestClient) -> None:
    """预约发布中的文章不能出现在相关推荐里。"""
    setup_account(client)
    target = _tagged(client, "目标", ["python"])
    future = _tagged(client, "预约中", ["python"], publish=False)
    _schedule(client, future["id"], offset_hours=2)

    detail = client.get(f"/api/blog/posts/{target['slug']}").json()["data"]

    assert detail["related"] == []


def test_article_history(client: TestClient) -> None:
    assert client.get("/api/blog/admin/posts/1/revisions").status_code == 401
    setup_account(client)
    post = _create(client)
    url = f"/api/blog/admin/posts/{post['id']}"
    client.patch(url, json={"title": post["title"]})
    assert client.get(url + "/revisions").json()["data"] == []
    for index in range(31):
        assert client.patch(url, json={"content": str(index)}).status_code == 200
    rows = client.get(url + "/revisions").json()["data"]
    assert len(rows) == 30
    path = f"/revisions/{rows[0]['id']}"
    assert client.get(url + path).json()["data"]["content"] == "29"
    other = _create(client, title="Other")
    assert client.get(f"/api/blog/admin/posts/{other['id']}" + path).status_code == 404
    assert client.delete(url).status_code == 200
    assert client.get(url + "/revisions").json()["data"] == []
