"""博客模块数据访问层。"""

from __future__ import annotations

from collections.abc import Sequence
from datetime import datetime
from typing import Any

from sqlalchemy import Select, delete, func, select, update
from sqlalchemy.ext.asyncio import AsyncSession
from sqlalchemy.orm import defer
from sqlalchemy.orm.attributes import InstrumentedAttribute

from app.core.utils import utc_now_naive
from app.modules.blog.models import Category, Post, PostRevision, PostStatus, Tag, post_tags

# 排序白名单（规划书 3.2：sort_by 需白名单校验）
POST_SORT_FIELDS: dict[str, InstrumentedAttribute[Any]] = {
    "created_at": Post.created_at,
    "updated_at": Post.updated_at,
    "published_at": Post.published_at,
    "title": Post.title,
    "id": Post.id,
}
DEFAULT_POST_SORT = "created_at"


def _defer_content(stmt: Select) -> Select[Any]:
    """把 LONGTEXT 正文列从查询里推迟。

    列表、归档、相邻文章、sitemap/RSS 这些场景只序列化摘要级字段，
    却要把可能几百 KB 的正文逐篇从 MySQL 拉回来再丢弃。``defer`` 让正文
    不进 SELECT；这些路径下若误访问 ``post.content`` 会立即抛
    ``MissingGreenlet`` 而不是悄悄回查，开发期就能暴露误用。
    """
    return stmt.options(defer(Post.content))


# ---------------- posts ----------------


async def get_post(db: AsyncSession, post_id: int, *, lock: bool = False) -> Post | None:
    stmt = select(Post).where(Post.id == post_id)
    result = await db.execute(stmt.with_for_update() if lock else stmt)
    return result.scalar_one_or_none()


async def get_post_by_slug(db: AsyncSession, slug: str) -> Post | None:
    result = await db.execute(select(Post).where(Post.slug == slug))
    return result.scalar_one_or_none()


async def slug_exists(db: AsyncSession, slug: str, *, exclude_id: int | None = None) -> bool:
    stmt = select(func.count()).select_from(Post).where(Post.slug == slug)
    if exclude_id is not None:
        stmt = stmt.where(Post.id != exclude_id)
    return int((await db.execute(stmt)).scalar_one()) > 0


async def increment_views(db: AsyncSession, post_id: int) -> int:
    """阅读数原子自增并返回新值。

    ``UPDATE views = views + 1`` 保证并发下不丢计数；MySQL 的 UPDATE
    不支持 RETURNING，所以同会话再 SELECT 一次取回新值。调用方在
    **公开详情**里调用——草稿 404 不会走到这里，后台预览也不计数。
    """
    await db.execute(update(Post).where(Post.id == post_id).values(views=Post.views + 1))
    await db.commit()
    result = await db.execute(select(Post.views).where(Post.id == post_id))
    return int(result.scalar_one())


def published_conditions() -> tuple[Any, ...]:
    """「公开可见」的过滤条件。

    三个条件缺一不可：

    1. ``status`` 是已发布；
    2. ``published_at`` 非空（转回草稿不清空它，但从未发布过的仍为空）；
    3. ``published_at <= 现在`` —— **定时发布**靠这一条实现：把发布时间设到未来，
       到点自动对外可见，不需要任何调度器。

    抽成函数是因为有六七处查询要用（列表、归档、sitemap、RSS、详情、相邻文章），
    分散写容易出现「某处忘了加时间条件」这种只在预约发布时才暴露的漏洞。
    """
    return (
        Post.status == int(PostStatus.PUBLISHED),
        Post.published_at.is_not(None),
        Post.published_at <= utc_now_naive(),
    )


def build_post_query(
    *,
    statuses: Sequence[PostStatus] | None = None,
    category_id: int | None = None,
    tag_id: int | None = None,
    keyword: str | None = None,
    visible_only: bool = False,
    with_content: bool = True,
) -> Select[Any]:
    """构造文章查询（过滤条件全部为可选）。

    ``visible_only=True`` 时只返回**此刻对外可见**的文章（含定时发布的判定），
    公开端点必须传；后台管理端点不传，草稿与预约中的都要能看到。

    ``with_content=False`` 用于列表类查询：反正序列化时会把正文丢掉
    （``_brief`` 不含 content），没必要为每页 20 篇文章多拉几百 KB。
    """
    stmt = select(Post)
    if statuses is not None:
        stmt = stmt.where(Post.status.in_([int(s) for s in statuses]))
    if visible_only:
        stmt = stmt.where(*published_conditions())
    if category_id is not None:
        stmt = stmt.where(Post.category_id == category_id)
    if tag_id is not None:
        stmt = stmt.join(post_tags, post_tags.c.post_id == Post.id).where(
            post_tags.c.tag_id == tag_id
        )
    if keyword:
        pattern = f"%{keyword}%"
        stmt = stmt.where(Post.title.like(pattern) | Post.summary.like(pattern))
    if not with_content:
        stmt = _defer_content(stmt)
    return stmt


async def count_posts(db: AsyncSession, **filters: object) -> int:
    stmt = build_post_query(**filters)  # type: ignore[arg-type]
    return int((await db.execute(select(func.count()).select_from(stmt.subquery()))).scalar_one())


async def count_published_by_year(db: AsyncSession) -> list[tuple[int, int]]:
    """按年份统计已发布文章数量，用于归档页。

    不用 ``GROUP BY YEAR(published_at)``：对列包函数会让
    ``(status, published_at)`` 复合索引失效。文章量是个人站规模，
    把这一列拉回 Python 分组即可——WHERE 条件（status + published_at）
    恰好能被该索引**完全覆盖**，连回表都省了。
    """
    rows = await db.execute(select(Post.published_at).where(*published_conditions()))
    counts: dict[int, int] = {}
    for (stamp,) in rows.all():
        if stamp is not None:  # published_conditions 已排除 NULL，这里只为类型收窄
            counts[stamp.year] = counts.get(stamp.year, 0) + 1
    return sorted(counts.items(), reverse=True)


async def list_published_in_year(db: AsyncSession, year: int) -> list[Post]:
    # 范围条件而不是 YEAR(published_at) == year：后者无法使用索引
    start = datetime(year, 1, 1)
    end = datetime(year + 1, 1, 1)
    stmt = _defer_content(
        select(Post).where(
            *published_conditions(),
            Post.published_at >= start,
            Post.published_at < end,
        )
    ).order_by(
        # id 次级键：MySQL DATETIME 默认不留微秒，同一秒内发布的文章主键相同，
        # 只按 published_at 排序结果随机（见 MEMORY.md 的「DATETIME 精度陷阱」）
        Post.published_at.desc(),
        Post.id.desc(),
    )
    return list((await db.execute(stmt)).scalars().all())


async def list_published_entries(
    db: AsyncSession, *, limit: int | None = None, with_content: bool = True
) -> list[Post]:
    """按发布时间倒序取已发布文章，供归档页、sitemap、RSS 与搜索重建使用。

    ``with_content=False`` 给只取 slug/title/时间的调用方（归档、sitemap、RSS）；
    搜索重建要索引正文，必须保持 ``True``。
    """
    stmt = select(Post).where(*published_conditions())
    if not with_content:
        stmt = _defer_content(stmt)
    stmt = stmt.order_by(
        # 同上：同一秒发布的多篇必须有稳定的先后
        Post.published_at.desc(),
        Post.id.desc(),
    )
    if limit is not None:
        stmt = stmt.limit(limit)
    return list((await db.execute(stmt)).scalars().all())


async def get_neighbor_posts(db: AsyncSession, post: Post) -> tuple[Post | None, Post | None]:
    """取当前文章的相邻两篇（更早的一篇、更晚的一篇）。

    返回 ``(older, newer)``。排序口径与列表页一致（``published_at DESC, id DESC``），
    所以「上一篇」在列表里就在它上面一格。

    ``published_at`` 相等时靠 id 断先后——MySQL DATETIME 不留微秒，同一秒发布的
    两篇必须有确定的相对顺序，否则相邻文章会随机漂移。
    """
    if post.published_at is None:
        return None, None

    published = published_conditions()
    older = (Post.published_at < post.published_at) | (
        (Post.published_at == post.published_at) & (Post.id < post.id)
    )
    newer = (Post.published_at > post.published_at) | (
        (Post.published_at == post.published_at) & (Post.id > post.id)
    )

    async def pick(condition: Any, *order: Any) -> Post | None:
        # 相邻文章只取 slug/title 做跳转，正文不必加载
        result = await db.execute(
            _defer_content(select(Post).where(*published, Post.id != post.id, condition))
            .order_by(*order)
            .limit(1)
        )
        return result.scalar_one_or_none()

    return (
        await pick(older, Post.published_at.desc(), Post.id.desc()),
        await pick(newer, Post.published_at.asc(), Post.id.asc()),
    )


# ---------------- categories ----------------


async def list_categories(db: AsyncSession) -> list[Category]:
    result = await db.execute(select(Category).order_by(Category.name))
    return list(result.scalars().all())


async def get_category(db: AsyncSession, category_id: int) -> Category | None:
    result = await db.execute(select(Category).where(Category.id == category_id))
    return result.scalar_one_or_none()


async def get_category_by_slug(db: AsyncSession, slug: str) -> Category | None:
    result = await db.execute(select(Category).where(Category.slug == slug))
    return result.scalar_one_or_none()


async def get_category_by_name(db: AsyncSession, name: str) -> Category | None:
    """按名称查分类，**忽略大小写**。

    显式用 ``lower()`` 而不是依赖 MySQL 的 collation：库/表的 collation 若被改过
    （或换成大小写敏感的），查重行为会静默变化——那是很难发现的一类 bug。
    分类数量很少，函数索引失效无所谓。
    """
    result = await db.execute(
        select(Category).where(func.lower(Category.name) == name.lower()).limit(1)
    )
    return result.scalar_one_or_none()


async def add_category(db: AsyncSession, category: Category) -> Category:
    db.add(category)
    await db.flush()
    return category


# ---------------- tags ----------------


async def list_tags(db: AsyncSession) -> list[Tag]:
    result = await db.execute(select(Tag).order_by(Tag.name))
    return list(result.scalars().all())


async def get_tags_by_ids(db: AsyncSession, tag_ids: Sequence[int]) -> list[Tag]:
    if not tag_ids:
        return []
    result = await db.execute(select(Tag).where(Tag.id.in_(list(tag_ids))))
    return list(result.scalars().all())


async def get_tag(db: AsyncSession, tag_id: int) -> Tag | None:
    result = await db.execute(select(Tag).where(Tag.id == tag_id))
    return result.scalar_one_or_none()


async def get_tag_by_slug(db: AsyncSession, slug: str) -> Tag | None:
    result = await db.execute(select(Tag).where(Tag.slug == slug))
    return result.scalar_one_or_none()


async def get_tag_by_name(db: AsyncSession, name: str) -> Tag | None:
    """按名称查标签，**忽略大小写**（理由见 ``get_category_by_name``）。"""
    result = await db.execute(select(Tag).where(func.lower(Tag.name) == name.lower()).limit(1))
    return result.scalar_one_or_none()


async def add_tag(db: AsyncSession, tag: Tag) -> Tag:
    db.add(tag)
    await db.flush()
    return tag


# ---------------- post_tags ----------------


async def replace_post_tags(db: AsyncSession, post_id: int, tag_ids: Sequence[int]) -> None:
    """整体替换文章的标签关联。"""
    await db.execute(delete(post_tags).where(post_tags.c.post_id == post_id))
    unique_ids = list(dict.fromkeys(tag_ids))
    if unique_ids:
        await db.execute(
            post_tags.insert(),
            [{"post_id": post_id, "tag_id": tag_id} for tag_id in unique_ids],
        )
    await db.flush()


async def get_tag_ids_for_post(db: AsyncSession, post_id: int) -> list[int]:
    result = await db.execute(select(post_tags.c.tag_id).where(post_tags.c.post_id == post_id))
    return [int(row[0]) for row in result.all()]


async def list_related_posts(
    db: AsyncSession,
    post: Post,
    tag_ids: Sequence[int],
    *,
    limit: int = 3,
) -> list[Post]:
    """按「共同标签数」推荐相关文章。

    只推荐**公开可见**的文章（预约发布中的不能提前露出来）。共同标签数相同时
    按发布时间倒序，与列表页观感一致。

    标签完全不重合就不推荐——宁可少给几条，也不要拿「同一分类的任意文章」凑数。
    """
    if not tag_ids:
        return []

    shared = func.count(post_tags.c.tag_id).label("shared")
    stmt = (
        _defer_content(
            select(Post, shared)
            .join(post_tags, post_tags.c.post_id == Post.id)
            .where(
                *published_conditions(),
                Post.id != post.id,
                post_tags.c.tag_id.in_(list(tag_ids)),
            )
        )
        # GROUP BY 主键时 MySQL 允许选择同表其它列（函数依赖），不必把列全列出来
        .group_by(Post.id)
        .order_by(shared.desc(), Post.published_at.desc(), Post.id.desc())
        .limit(limit)
    )
    rows = await db.execute(stmt)
    return [row[0] for row in rows.all()]


async def load_taxonomy(
    db: AsyncSession, posts: Sequence[Post]
) -> tuple[dict[int, Category], dict[int, list[Tag]]]:
    """批量加载文章的分类与标签，避免逐篇查询造成 N+1。"""
    if not posts:
        return {}, {}

    post_ids = [post.id for post in posts]
    category_ids = {post.category_id for post in posts if post.category_id is not None}

    categories: dict[int, Category] = {}
    if category_ids:
        rows = await db.execute(select(Category).where(Category.id.in_(category_ids)))
        categories = {category.id: category for category in rows.scalars().all()}

    tag_rows = await db.execute(
        select(post_tags.c.post_id, Tag)
        .join(Tag, Tag.id == post_tags.c.tag_id)
        .where(post_tags.c.post_id.in_(post_ids))
        .order_by(Tag.name)
    )
    tags_by_post: dict[int, list[Tag]] = {}
    for post_id, tag in tag_rows.all():
        tags_by_post.setdefault(int(post_id), []).append(tag)

    return categories, tags_by_post


# ---------------- 使用量与合并（后台标签 / 分类治理） ----------------


async def count_posts_for_category(db: AsyncSession, category_id: int) -> int:
    """该分类下的文章数。

    含草稿：删除分类会影响草稿（``category_id`` 被置空），只统计已发布会让用户
    低估影响面——他看到的数字应当等于「这一删会牵动几篇文章」。
    """
    result = await db.execute(
        select(func.count()).select_from(Post).where(Post.category_id == category_id)
    )
    return int(result.scalar_one())


async def count_posts_for_tag(db: AsyncSession, tag_id: int) -> int:
    result = await db.execute(
        select(func.count()).select_from(post_tags).where(post_tags.c.tag_id == tag_id)
    )
    return int(result.scalar_one())


async def list_published_post_ids_for_category(db: AsyncSession, category_id: int) -> list[int]:
    result = await db.execute(
        select(Post.id).where(Post.category_id == category_id, *published_conditions())
    )
    return [int(pid) for pid in result.scalars().all()]


async def list_published_post_ids_for_tag(db: AsyncSession, tag_id: int) -> list[int]:
    result = await db.execute(
        select(Post.id)
        .join(post_tags, post_tags.c.post_id == Post.id)
        .where(post_tags.c.tag_id == tag_id, *published_conditions())
    )
    return [int(pid) for pid in result.scalars().all()]


async def list_category_usage_counts(db: AsyncSession) -> dict[int, int]:
    """一次查出全部分类的文章数，供管理页列表用（避免逐行查询）。"""
    rows = await db.execute(
        select(Post.category_id, func.count())
        .where(Post.category_id.is_not(None))
        .group_by(Post.category_id)
    )
    return {
        int(category_id): int(count) for category_id, count in rows.all() if category_id is not None
    }


async def list_tag_usage_counts(db: AsyncSession) -> dict[int, int]:
    rows = await db.execute(select(post_tags.c.tag_id, func.count()).group_by(post_tags.c.tag_id))
    return {int(tag_id): int(count) for tag_id, count in rows.all()}


async def merge_tag_into(db: AsyncSession, source_id: int, target_id: int) -> None:
    """把 source 标签的文章关联整体转移到 target，然后删掉 source。

    不能直接 ``UPDATE post_tags SET tag_id = target``：``post_tags`` 的主键是
    ``(post_id, tag_id)``，那些**同时打了两个标签**的文章会产生重复行 → 撞主键。
    所以先求出两侧的交集、删掉 target 侧的重复行，再整体改指，最后删标签。
    """
    source_posts = set(
        (await db.execute(select(post_tags.c.post_id).where(post_tags.c.tag_id == source_id)))
        .scalars()
        .all()
    )
    target_posts = set(
        (await db.execute(select(post_tags.c.post_id).where(post_tags.c.tag_id == target_id)))
        .scalars()
        .all()
    )

    duplicates = source_posts & target_posts
    if duplicates:
        await db.execute(
            delete(post_tags).where(
                post_tags.c.tag_id == target_id,
                post_tags.c.post_id.in_(duplicates),
            )
        )

    await db.execute(
        update(post_tags).where(post_tags.c.tag_id == source_id).values(tag_id=target_id)
    )
    await db.execute(delete(Tag).where(Tag.id == source_id))
    await db.flush()


async def save_revision(db: AsyncSession, post: Post, snapshot: str) -> None:
    db.add(
        PostRevision(
            post_id=post.id, title=post.title, snapshot=snapshot, created_at=utc_now_naive()
        )
    )
    await db.flush()
    cutoff = await db.scalar(
        select(PostRevision.id)
        .where(PostRevision.post_id == post.id)
        .order_by(PostRevision.id.desc())
        .offset(30)
        .limit(1)
    )
    if cutoff is not None:
        await db.execute(
            delete(PostRevision).where(PostRevision.post_id == post.id, PostRevision.id <= cutoff)
        )


async def list_revisions(db: AsyncSession, post_id: int) -> Sequence[PostRevision]:
    stmt = (
        select(PostRevision)
        .options(defer(PostRevision.snapshot))
        .where(PostRevision.post_id == post_id)
        .order_by(PostRevision.id.desc())
        .limit(30)
    )
    return (await db.scalars(stmt)).all()


async def get_revision(db: AsyncSession, post_id: int, revision_id: int) -> PostRevision | None:
    return await db.scalar(
        select(PostRevision).where(PostRevision.post_id == post_id, PostRevision.id == revision_id)
    )
