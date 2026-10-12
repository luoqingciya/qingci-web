"""首页模块数据访问层。"""

from __future__ import annotations

from sqlalchemy import select
from sqlalchemy.ext.asyncio import AsyncSession

from app.core.utils import utc_now_naive
from app.modules.home.models import SiteConfig

# 单行表固定主键
SINGLE_ROW_ID = 1


async def get_config(db: AsyncSession) -> SiteConfig | None:
    """取唯一配置行，不存在返回 ``None``。"""
    result = await db.execute(select(SiteConfig).order_by(SiteConfig.id).limit(1))
    return result.scalar_one_or_none()


def build_config(**values: object) -> SiteConfig:
    """构造配置行（不落库）。"""
    return SiteConfig(updated_at=utc_now_naive(), **values)  # type: ignore[arg-type]


async def add_config(db: AsyncSession, config: SiteConfig) -> SiteConfig:
    db.add(config)
    await db.flush()
    return config
