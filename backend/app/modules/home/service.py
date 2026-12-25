"""首页模块业务逻辑。

缓存策略（规划书 3.8）：站点配置读缓存 5 分钟，写入后主动清空本进程缓存。

**多 worker 说明**：生产以 ``--workers 2`` 启动，``clear()`` 只作用于处理写请求的那个
worker，另一个 worker 最多继续返回旧值 ``CONFIG_CACHE_TTL`` 秒。个人站可接受；
若将来要求强一致，需换成共享缓存（规划书明确不引入 Redis，故保持现状）。
"""

from __future__ import annotations

from typing import Any

from sqlalchemy.ext.asyncio import AsyncSession

from app.core.cache import SimpleCache
from app.core.errors import BizError, ErrorCode
from app.core.utils import to_iso8601, utc_now_naive
from app.modules.home import repository as repo
from app.modules.home.models import SiteConfig
from app.modules.home.schemas import (
    DEFAULT_ICP_LINK,
    DEFAULT_POLICE_LINK,
    SiteConfigUpdate,
)

CONFIG_CACHE_TTL = 300
_CACHE_KEY = "site_config"
_config_cache: SimpleCache[dict[str, Any]] = SimpleCache(ttl=CONFIG_CACHE_TTL)

# 公开视图暴露的字段（不含 about_content，它由 /about 单独提供）
PUBLIC_FIELDS: tuple[str, ...] = (
    "site_name",
    "tagline",
    "favicon",
    "hero_images",
    "footer_text",
    "social_links",
    "theme",
    "icp_enabled",
    "icp_number",
    "icp_link",
    "police_enabled",
    "police_number",
    "police_link",
    "police_icon",
)

DEFAULT_ABOUT = """## 关于

这里还没有内容。登录后台后可在「站点设置」中编辑关于页。

- 博客：沉淀作品与长文
- 分享：记录当下的状态
- 考试：按链接参与的练习与测验
"""


def _defaults() -> dict[str, Any]:
    """数据库尚无配置行时的兜底值，保证接口永不 404。"""
    return {
        "site_name": "清辞",
        "tagline": "记录与输出",
        "favicon": None,
        "hero_images": [],
        "about_content": DEFAULT_ABOUT,
        "footer_text": "© 清辞",
        "social_links": [],
        # 外观默认值：夜空渐变背景 + 樱粉主色（见 frontend/src/styles/global.css）
        "theme": {
            "background_image": None,
            "background_blur": 6,
            "background_dim": 58,
            "background_fixed": True,
            "home_widgets": ["clock", "quote", "random"],
            "accent": None,
            "accent_secondary": None,
        },
        "icp_enabled": False,
        "icp_number": None,
        "icp_link": DEFAULT_ICP_LINK,
        "police_enabled": False,
        "police_number": None,
        "police_link": DEFAULT_POLICE_LINK,
        "police_icon": None,
    }


def _row_values(row: SiteConfig) -> dict[str, Any]:
    return {field: getattr(row, field) for field in (*PUBLIC_FIELDS, "about_content")}


def _public_payload(values: dict[str, Any], updated_at: str | None) -> dict[str, Any]:
    payload: dict[str, Any] = {field: values.get(field) for field in PUBLIC_FIELDS}
    # JSON 列可能为 NULL，统一成数组，前端无需判空
    payload["hero_images"] = list(payload.get("hero_images") or [])
    payload["social_links"] = list(payload.get("social_links") or [])
    # theme 是 JSON 列，可能是 NULL 或历史遗留的不完整对象；
    # 用默认值补齐，前端就不必到处判空
    payload["theme"] = {**_defaults()["theme"], **(payload.get("theme") or {})}
    payload["updated_at"] = updated_at
    return payload


async def get_public_config(db: AsyncSession) -> dict[str, Any]:
    """公开站点配置（首页壳子与页脚所需）。"""
    cached = _config_cache.get(_CACHE_KEY)
    if cached is not None:
        return cached

    row = await repo.get_config(db)
    if row is None:
        payload = _public_payload(_defaults(), None)
    else:
        payload = _public_payload(_row_values(row), to_iso8601(row.updated_at))

    _config_cache.set(_CACHE_KEY, payload)
    return payload


async def get_about(db: AsyncSession) -> dict[str, Any]:
    """关于页内容（Markdown）。"""
    row = await repo.get_config(db)
    if row is None:
        return {"about_content": DEFAULT_ABOUT, "updated_at": None}
    return {
        "about_content": row.about_content or "",
        "updated_at": to_iso8601(row.updated_at),
    }


async def update_config(db: AsyncSession, payload: SiteConfigUpdate) -> dict[str, Any]:
    """部分更新站点配置，并清空本进程缓存。

    ``theme`` 是**合并**而不是整体替换：外观设置项会越来越多，
    只改主色时不该把背景图重置回默认值。因此对嵌套模型也取
    ``exclude_unset``，只把真正传了的键并进去。
    """
    values = payload.model_dump(exclude_unset=True)
    theme_patch: dict[str, Any] | None = None
    if "theme" in values:
        theme_patch = payload.theme.model_dump(exclude_unset=True) if payload.theme else {}
        del values["theme"]

    if not values and theme_patch is None:
        raise BizError(ErrorCode.PARAM_INVALID, "没有需要更新的字段")

    row = await repo.get_config(db)
    if row is None:
        # 迁移已插入默认行，此处兜住「行被误删」的情况
        row = repo.build_config(**{**_defaults(), **values})
        if theme_patch:
            row.theme = theme_patch
        await repo.add_config(db, row)
    else:
        for field, value in values.items():
            setattr(row, field, value)
        if theme_patch is not None:
            row.theme = {**(row.theme or {}), **theme_patch}
        row.updated_at = utc_now_naive()

    await db.commit()
    await db.refresh(row)

    _config_cache.clear()
    return _public_payload(_row_values(row), to_iso8601(row.updated_at))


def clear_config_cache() -> None:
    """清空站点配置缓存。测试与运维使用。"""
    _config_cache.clear()
