"""博客 SEO 与 RSS（规划书 8.3）。

``/sitemap.xml``、``/robots.txt``、``/feed.xml`` 必须挂在**站点根路径**，
因此本模块单独导出一个不带 ``/api`` 前缀的 router，由 ``main.py`` 直接挂载。

地址推导：生产环境博客位于 ``blog.<根域名>``，本地位于 ``<site_url>/blog``。
"""

from __future__ import annotations

import json
from datetime import UTC
from email.utils import format_datetime
from html import escape as html_escape
from urllib.parse import urljoin, urlsplit
from xml.sax.saxutils import escape

from fastapi import APIRouter, Request
from fastapi.responses import HTMLResponse, Response

from app.core.config import settings
from app.core.utils import to_iso8601, utc_now
from app.modules.auth.dependencies import DbSession
from app.modules.blog import repository, service
from app.modules.blog.urls import area_base, blog_base_url, post_url
from app.modules.home.service import get_public_config
from app.modules.ops.models import OpsKvState

router = APIRouter(tags=["seo"])

_XML_HEADER = '<?xml version="1.0" encoding="UTF-8"?>'
FEED_LIMIT = 20


def _rfc822(value) -> str:
    """转为 RFC 822 时间（RSS 的 pubDate 要求）。"""
    aware = value if value.tzinfo else value.replace(tzinfo=UTC)
    return format_datetime(aware)


async def _modules(db: DbSession) -> dict[str, bool]:
    row = await db.get(OpsKvState, "platform_modules")
    try:
        data = json.loads(row.value_json) if row else {}
    except ValueError:
        return {}
    return data if isinstance(data, dict) else {}


def _sitemap_base(sub: str) -> str:
    return (
        area_base(sub) if settings.is_production and sub in {"blog", "share"} else settings.site_url
    )


@router.get("/sitemap.xml", include_in_schema=False)
async def sitemap(request: Request, db: DbSession) -> Response:
    """子域部署时每份站点地图只列出自身域名的公开页面。"""
    sub = _subdomain_of(request)
    single = not settings.is_production
    enabled = await _modules(db)
    pages = []
    posts = []
    if sub not in _ROBOTS_CLOSED_SUBDOMAINS:
        if single or sub not in {"blog", "share"}:
            pages.extend([settings.site_url + "/", settings.site_url + "/about"])
            if enabled.get("enable_portal", True):
                pages.append(settings.site_url + "/portal")
        if (single or sub == "share") and enabled.get("enable_share", True):
            pages.append(settings.site_url + "/share/" if single else area_base("share") + "/")
        if (single or sub == "blog") and enabled.get("enable_blog", True):
            pages.extend([blog_base_url() + "/", blog_base_url() + "/archive"])
            posts = await service.list_sitemap_entries(db)
    lines = [
        _XML_HEADER,
        '<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">',
        *(f"  <url><loc>{escape(url)}</loc></url>" for url in pages),
    ]
    for post in posts:
        lines.append(
            "  <url>"
            f"<loc>{escape(post_url(post.slug))}</loc>"
            f"<lastmod>{escape(to_iso8601(post.updated_at) or '')}</lastmod>"
            "</url>"
        )
    lines.append("</urlset>")
    return Response("\n".join(lines), media_type="application/xml")


# 这些子域的页面不应进搜索引擎：考试端只给考生答题，后台更不该被收录
_ROBOTS_CLOSED_SUBDOMAINS = frozenset({"admin", "exam"})


def _subdomain_of(request: Request) -> str:
    """取 Host 的首段（``exam.example.com:443`` → ``exam``）。"""
    host = (request.headers.get("host") or "").split(":")[0].strip().lower()
    return host.split(".")[0] if host else ""


@router.get("/robots.txt", include_in_schema=False)
async def robots(request: Request) -> Response:
    """爬虫规则：公开站点允许抓取，考试端与后台一律拒绝。

    OpenResty 模板里写着「robots.txt 由后端按子域名返回」，但早期实现不读
    ``Host``，对 ``exam.`` / ``admin.`` 同样返回 ``Allow: /``，与站点意图不符。
    """
    if _subdomain_of(request) in _ROBOTS_CLOSED_SUBDOMAINS:
        body = "\n".join(["User-agent: *", "Disallow: /", ""])
        return Response(body, media_type="text/plain")

    body = "\n".join(
        [
            "User-agent: *",
            "Allow: /",
            "Disallow: /admin",
            "Disallow: /api/",
            "",
            f"Sitemap: {_sitemap_base(_subdomain_of(request))}/sitemap.xml",
            "",
        ]
    )
    return Response(body, media_type="text/plain")


@router.get("/feed.xml", include_in_schema=False)
async def feed(db: DbSession) -> Response:
    """RSS 2.0（仅已发布文章，按发布时间倒序）。"""
    if not (await _modules(db)).get("enable_blog", True):
        return Response(status_code=404)
    posts = await service.list_feed_entries(db, limit=FEED_LIMIT)
    channel_title = escape(f"{settings.APP_NAME} 博客")
    channel_link = escape(blog_base_url())

    items: list[str] = []
    for post in posts:
        link = post_url(post.slug)
        published = post.published_at or post.created_at
        items.append(
            "    <item>"
            f"<title>{escape(post.title)}</title>"
            f"<link>{escape(link)}</link>"
            f'<guid isPermaLink="true">{escape(link)}</guid>'
            f"<pubDate>{_rfc822(published)}</pubDate>"
            f"<description>{escape(post.summary or '')}</description>"
            "</item>"
        )

    body = "\n".join(
        [
            _XML_HEADER,
            '<rss version="2.0">',
            "  <channel>",
            f"    <title>{channel_title}</title>",
            f"    <link>{channel_link}</link>",
            f"    <description>{escape(settings.APP_NAME)}</description>",
            "    <language>zh-CN</language>",
            f"    <lastBuildDate>{_rfc822(utc_now())}</lastBuildDate>",
            *items,
            "  </channel>",
            "</rss>",
        ]
    )
    return Response(body, media_type="application/rss+xml; charset=utf-8")


@router.get("/social-card/{slug}", include_in_schema=False)
async def social_card(slug: str, db: DbSession) -> Response:
    """分享链接提供无需执行 JS 的预览信息，访客转至文章原址，不重复计数。"""
    post = await repository.get_post_by_slug(db, slug)
    if (
        not post
        or not service.is_publicly_visible(post)
        or not (await _modules(db)).get("enable_blog", True)
    ):
        return Response(status_code=404, headers={"Cache-Control": "no-store"})
    config = await get_public_config(db)
    url = html_escape(post_url(post.slug))
    name = html_escape(config["site_name"])
    title = html_escape(post.title)
    description = html_escape((post.summary or config.get("tagline") or post.title)[:200])
    fallback = settings.site_url + "/lake-card.jpg"
    try:
        candidate = urljoin(settings.site_url + "/", post.cover or fallback)
        parsed = urlsplit(candidate)
        image = candidate if parsed.scheme in ("https", "http") and parsed.hostname else fallback
    except ValueError:
        image = fallback
    image = html_escape(image)
    return HTMLResponse(
        f"""<!doctype html>
<html lang="zh-CN"><head><meta charset="utf-8"><title>{title} · {name}</title>
<link rel="canonical" href="{url}"><meta name="robots" content="noindex,follow">
<meta property="og:type" content="article"><meta property="og:site_name" content="{name}">
<meta property="og:url" content="{url}"><meta property="og:title" content="{title}">
<meta property="og:description" content="{description}"><meta property="og:image" content="{image}">
<meta name="twitter:card" content="summary_large_image"><meta name="twitter:title" content="{title}">
<meta name="twitter:description" content="{description}"><meta name="twitter:image" content="{image}">
<meta http-equiv="refresh" content="0;url={url}"></head>
<body><a href="{url}">{title}</a></body></html>""",
        headers={"Cache-Control": "no-store"},
    )
