"""博客板块的 URL 推导。

单独成模块的原因：``seo.py``（sitemap/RSS）与 ``service.py``（自动发分享需要文章链接）
都要用这些函数，若放在 ``seo.py`` 里会让 ``service`` ↔ ``seo`` 形成循环导入。
"""

from __future__ import annotations

import re

from app.core.config import settings

_AREA_HOST_PATTERN = re.compile(r"^(www|blog|share|admin|exam)\.")


def area_base(area: str) -> str:
    """把 site_url 换成指定板块的根地址。"""
    scheme, _, host = settings.site_url.partition("://")
    host = _AREA_HOST_PATTERN.sub("", host)
    if not settings.is_production:
        return f"{scheme}://{host}"
    return f"{scheme}://{area}.{host}"


def blog_base_url() -> str:
    """博客板块根地址（生产为 blog.<根域名>，本地为 <site_url>/blog）。"""
    if settings.is_production:
        return area_base("blog")
    return f"{settings.site_url}/blog"


def post_url(slug: str) -> str:
    """文章的对外可访问地址。"""
    return f"{blog_base_url()}/{slug}"
