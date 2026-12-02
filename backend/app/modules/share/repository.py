"""生活分享模块数据访问层。"""

from __future__ import annotations

from typing import Any

from sqlalchemy import Select, func, select
from sqlalchemy.ext.asyncio import AsyncSession
from sqlalchemy.orm.attributes import InstrumentedAttribute

from app.core.utils import utc_now_naive
from app.modules.share.models import Share

# 排序白名单（规划书 3.2）
SHARE_SORT_FIELDS: dict[str, InstrumentedAttribute[Any]] = {
    "created_at": Share.created_at,
    "id": Share.id,
}
DEFAULT_SHARE_SORT = "created_at"


async def get_share(db: AsyncSession, share_id: int) -> Share | None:
    result = await db.execute(select(Share).where(Share.id == share_id))
    return result.scalar_one_or_none()


def build_share_query(*, keyword: str | None = None, mood: str | None = None) -> Select[Any]:
    """构造分享查询。"""
    stmt = select(Share)
    if keyword:
        stmt = stmt.where(Share.content.like(f"%{keyword}%"))
    if mood:
        stmt = stmt.where(Share.mood == mood)
    return stmt


async def list_all_shares(db: AsyncSession, *, limit: int | None = None) -> list[Share]:
    """按时间倒序取全部动态，供搜索索引全量重建使用。"""
    stmt = select(Share).order_by(Share.created_at.desc(), Share.id.desc())
    if limit is not None:
        stmt = stmt.limit(limit)
    return list((await db.execute(stmt)).scalars().all())


async def add_share(db: AsyncSession, share: Share) -> Share:
    db.add(share)
    await db.flush()
    return share


def build_share(*, content: str, images: list[str], mood: str | None) -> Share:
    return Share(
        content=content,
        images=images or [],
        mood=mood,
        created_at=utc_now_naive(),
    )


async def count_shares(db: AsyncSession) -> int:
    return int((await db.execute(select(func.count()).select_from(Share))).scalar_one())
