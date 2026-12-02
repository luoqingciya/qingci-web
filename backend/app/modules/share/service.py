"""生活分享模块业务逻辑。

- 分享没有草稿态：发布即公开（规划书 9.3 只有简单文本框 + 图片，未定义草稿流程）；
- 时间线按 ``created_at`` 倒序，编辑旧动态不会让它跳到顶部；
- ``create_auto_share`` 与 ``share_to_markdown`` 供博客模块调用，实现规划书 9.7 的桥接。
  依赖方向保持单向：blog → share，share 不反向依赖 blog，避免循环导入。
"""

from __future__ import annotations

from typing import Any

from sqlalchemy.ext.asyncio import AsyncSession

from app.core.crud import apply_patch, extract_patch
from app.core.errors import BizError, ErrorCode
from app.core.pagination import PageParams, paginate
from app.core.utils import to_iso8601
from app.modules.share import repository as repo
from app.modules.share.models import Share
from app.modules.share.schemas import ShareCreate, ShareUpdate
from app.modules.upload import cleanup

# 自动分享的文案模板（规划书 9.7：我写了新文章：《xxx》+ 链接）
AUTO_SHARE_TEMPLATE = "我写了新文章：《{title}》\n{url}"


def _to_payload(share: Share) -> dict[str, Any]:
    return {
        "id": share.id,
        "content": share.content,
        "images": list(share.images or []),
        "mood": share.mood,
        "created_at": to_iso8601(share.created_at),
    }


async def list_shares(
    db: AsyncSession, params: PageParams, *, mood: str | None = None
) -> tuple[list[dict[str, Any]], int]:
    """公开时间线（分页）。

    排序用 ``created_at`` + ``id`` 双键：MySQL 的 ``DATETIME`` 默认精度为 0 位小数，
    同一秒内创建的多条记录 ``created_at`` 完全相同，只按时间排序结果不确定。
    """
    clean_mood = mood.strip() if mood else None
    stmt = repo.build_share_query(keyword=params.keyword, mood=clean_mood or None)
    field, order = params.resolve_sort(repo.SHARE_SORT_FIELDS, repo.DEFAULT_SHARE_SORT)
    column = repo.SHARE_SORT_FIELDS[field]
    direction = column.desc if order == "desc" else column.asc
    id_direction = Share.id.desc if order == "desc" else Share.id.asc
    stmt = stmt.order_by(direction(), id_direction())

    rows, total = await paginate(db, stmt, params)
    return [_to_payload(row) for row in rows], total


async def get_share(db: AsyncSession, share_id: int) -> dict[str, Any]:
    share = await repo.get_share(db, share_id)
    if share is None:
        raise BizError(ErrorCode.SHARE_NOT_FOUND)
    return _to_payload(share)


async def create_share(db: AsyncSession, payload: ShareCreate) -> dict[str, Any]:
    share = repo.build_share(
        content=payload.content.strip(),
        images=payload.images,
        mood=payload.mood.strip() if payload.mood else None,
    )
    await repo.add_share(db, share)
    await db.commit()
    await db.refresh(share)
    return _to_payload(share)


async def update_share(db: AsyncSession, share_id: int, payload: ShareUpdate) -> dict[str, Any]:
    share = await repo.get_share(db, share_id)
    if share is None:
        raise BizError(ErrorCode.SHARE_NOT_FOUND)

    values = extract_patch(payload)

    if "content" in values and values["content"] is not None:
        values["content"] = values["content"].strip()
    if "mood" in values and values["mood"] is not None:
        values["mood"] = values["mood"].strip() or None

    apply_patch(share, values, touch_updated_at=False)

    # 更新后仍须满足「内容与图片至少其一」
    if not share.content.strip() and not (share.images or []):
        raise BizError(ErrorCode.PARAM_INVALID, "内容与图片至少填写一项")

    await db.commit()
    await db.refresh(share)
    return _to_payload(share)


async def delete_share(db: AsyncSession, share_id: int) -> None:
    share = await repo.get_share(db, share_id)
    if share is None:
        raise BizError(ErrorCode.SHARE_NOT_FOUND)

    # 先收集配图与正文里引用的站内图片 URL：删完就查不到了
    urls = cleanup.collect_urls_from(share.images, share.content)

    await db.delete(share)
    await db.commit()

    # **commit 之后**才清磁盘：此时这条动态不再算「引用者」，
    # 只有别处也没引用的图片才会被真正删掉（规划书 196 行）
    await cleanup.remove_unreferenced(db, urls)


# ---------------- 供博客模块调用的桥接能力 ----------------


async def create_auto_share(db: AsyncSession, *, title: str, url: str) -> dict[str, Any]:
    """博客发布时自动发一条分享（规划书 9.7）。

    调用方负责提交事务，以便与发布操作处于同一事务。
    """
    share = repo.build_share(
        content=AUTO_SHARE_TEMPLATE.format(title=title, url=url),
        images=[],
        mood=None,
    )
    await repo.add_share(db, share)
    return _to_payload(share)


async def get_share_model(db: AsyncSession, share_id: int) -> Share:
    """取 ORM 对象（供博客模块把分享转成草稿时读取原文）。"""
    share = await repo.get_share(db, share_id)
    if share is None:
        raise BizError(ErrorCode.SHARE_NOT_FOUND)
    return share
