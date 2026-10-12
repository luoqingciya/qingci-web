"""SEO 资源与 RSS（规划书 8.3）。

这三个资源挂在站点根路径，不带 /api 前缀。
"""

from __future__ import annotations

from fastapi.testclient import TestClient

from tests.auth_helpers import setup_account


def _create_published(client: TestClient, *, title: str, slug: str, summary: str = "") -> None:
    created = client.post(
        "/api/blog/admin/posts",
        json={"title": title, "slug": slug, "content": "正文内容", "summary": summary},
    ).json()["data"]
    client.post(f"/api/blog/admin/posts/{created['id']}/publish", json={"status": 1})


def test_robots_txt(client: TestClient) -> None:
    response = client.get("/robots.txt")

    assert response.status_code == 200
    body = response.text
    assert "User-agent: *" in body
    assert "Disallow: /api/" in body
    assert "Sitemap:" in body
    assert body.rstrip().endswith("sitemap.xml")


def test_sitemap_lists_home_about_and_published_posts(client: TestClient) -> None:
    setup_account(client)
    _create_published(client, title="已发布", slug="published-post")
    # 草稿不应出现在 sitemap 中
    client.post("/api/blog/admin/posts", json={"title": "草稿", "slug": "draft-post"})

    response = client.get("/sitemap.xml")

    assert response.status_code == 200
    assert response.headers["content-type"].startswith("application/xml")
    body = response.text
    assert body.startswith('<?xml version="1.0" encoding="UTF-8"?>')
    assert "<urlset" in body
    assert "published-post" in body
    assert "draft-post" not in body
    assert body.count("<url>") == 3  # 首页 + 关于 + 1 篇文章


def test_sitemap_is_valid_xml_when_empty(client: TestClient) -> None:
    response = client.get("/sitemap.xml")

    assert response.status_code == 200
    # 无文章时仍应是结构完整的 XML
    assert response.text.rstrip().endswith("</urlset>")


def test_feed_contains_published_posts(client: TestClient) -> None:
    setup_account(client)
    _create_published(client, title="RSS 文章", slug="rss-post", summary="这是摘要")

    response = client.get("/feed.xml")

    assert response.status_code == 200
    assert response.headers["content-type"].startswith("application/rss+xml")
    body = response.text
    assert '<rss version="2.0">' in body
    assert "<language>zh-CN</language>" in body
    assert "<title>RSS 文章</title>" in body
    assert "这是摘要" in body
    assert "rss-post" in body


def test_feed_excludes_drafts(client: TestClient) -> None:
    setup_account(client)
    client.post("/api/blog/admin/posts", json={"title": "草稿标题", "slug": "d"})

    body = client.get("/feed.xml").text

    assert "草稿标题" not in body
    assert "<item>" not in body


def test_feed_escapes_xml_special_characters(client: TestClient) -> None:
    setup_account(client)
    _create_published(
        client,
        title="A & B <tag>",
        slug="escape-post",
        summary='引号 " 与 & 符号',
    )

    body = client.get("/feed.xml").text

    assert "A &amp; B &lt;tag&gt;" in body
    assert "&amp;" in body
    # 未转义的裸 & 会破坏 XML
    assert "A & B" not in body
