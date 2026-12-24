"""博客模块业务逻辑。

要点：

- 新文章一律以**草稿**创建，通过 ``POST /posts/{id}/publish`` 发布；
- ``slug`` 未提供时按标题自动生成，中文转为拼音；
- ``summary`` 未提供时从正文提取纯文本摘要；
- 公开读取只返回已发布文章，草稿仅在登录后可见。
"""

from __future__ import annotations

import asyncio
import json
import re
import secrets
from collections.abc import Sequence
from datetime import UTC, datetime
from typing import Any

from sqlalchemy.ext.asyncio import AsyncSession

from app.core import accel
from app.core.crud import apply_patch, extract_patch
from app.core.errors import BizError, ErrorCode
from app.core.pagination import PageParams, paginate
from app.core.utils import to_iso8601, utc_now_naive
from app.modules.blog import repository as repo
from app.modules.blog.models import Category, Post, PostStatus, Tag
from app.modules.blog.schemas import (
    CategoryCreate,
    CategoryUpdate,
    PostCreate,
    PostFromShareRequest,
    PostUpdate,
    TagCreate,
    TagUpdate,
    normalize_slug,
)
from app.modules.blog.urls import post_url
from app.modules.share import service as share_service
from app.modules.upload import cleanup

SLUG_BASE_MAX_LENGTH = 190
SUMMARY_LIMIT = 160
#: slug 唯一化时随机 token 的重试上限（撞库概率 1/1600 万，实际到不了这里）
_SLUG_TOKEN_ATTEMPTS = 20


# ---------------- 序列化 ----------------


def _category_out(category: Category | None) -> dict[str, Any] | None:
    if category is None:
        return None
    return {"id": category.id, "name": category.name, "slug": category.slug}


def _tag_out(tag: Tag) -> dict[str, Any]:
    return {"id": tag.id, "name": tag.name, "slug": tag.slug}


def _brief(post: Post, category: Category | None, tags: list[Tag]) -> dict[str, Any]:
    return {
        "id": post.id,
        "title": post.title,
        "slug": post.slug,
        "summary": post.summary,
        "cover": post.cover,
        "category": _category_out(category),
        "tags": [_tag_out(tag) for tag in tags],
        "status": int(post.status),
        "published_at": to_iso8601(post.published_at),
        "created_at": to_iso8601(post.created_at),
        "updated_at": to_iso8601(post.updated_at),
    }


async def _detail_payload_with_tags(
    db: AsyncSession, post: Post
) -> tuple[dict[str, Any], list[Tag]]:
    categories, tags_by_post = await repo.load_taxonomy(db, [post])
    tags = tags_by_post.get(post.id, [])
    payload = _brief(post, categories.get(post.category_id or -1), tags)
    payload["content"] = post.content
    return payload, tags


async def _detail_payload(db: AsyncSession, post: Post) -> dict[str, Any]:
    payload, _ = await _detail_payload_with_tags(db, post)
    return payload


def _neighbor_brief(post: Post | None) -> dict[str, Any] | None:
    """相邻文章的跳转信息：只要 slug 与标题。"""
    if post is None:
        return None
    return {"slug": post.slug, "title": post.title}


def _to_naive_utc(value: datetime) -> datetime:
    """把时间统一成「naive UTC 且截断到秒」——库里存的就是这个口径。

    两件事：

    1. 前端用 `toISOString()` 提交（带 `Z`），pydantic 解析出来是 aware datetime；
       直接塞进 MySQL 的 DATETIME 会丢掉时区信息，导致整体偏移几小时。
    2. **必须截断微秒**：`posts.published_at` 是 `DATETIME(0)`，MySQL 对超出的
       精度是**四舍五入**而非截断——`15:54:19.668` 写进去变成 `15:54:20`，于是
       「刚发布的文章」在 `published_at <= 现在` 这个条件上会被判成「还没到时间」
       而查不到（公开列表空、归档少一篇，只在发布的同一秒内出现，极难复现）。
    """
    if value.tzinfo is not None:
        value = value.astimezone(UTC).replace(tzinfo=None)
    return value.replace(microsecond=0)


def is_publicly_visible(post: Post) -> bool:
    """文章此刻是否对外可见。

    两个条件：已发布、且已到发布时间。**定时发布**就靠第二条——把发布时间设到
    未来，到点自动放行，不需要任何调度器（与「无后台调度器」的整体取舍一致）。

    注意「转回草稿不清空 ``published_at``」，所以不能只看时间，状态必须一起判。
    """
    if int(post.status) != int(PostStatus.PUBLISHED):
        return False
    return post.published_at is not None and post.published_at <= utc_now_naive()


# ---------------- slug 与摘要 ----------------


def derive_summary(content: str, limit: int = SUMMARY_LIMIT) -> str:
    """从 Markdown 正文提取纯文本摘要（由 Rust `qingci_accel` 实现）。"""
    return accel.derive_summary(content, limit)


def _slugify(text: str) -> str:
    """标题 → slug 基座：英文原样、中文逐字转拼音，其余字符折叠成连字符。

    例：「青瓷与诗 2026」→ ``qing-ci-yu-shi-2026``；「Vue3 入门」→ ``vue3-ru-men``。
    纯符号标题得到空串，由调用方用 ``post`` / ``kind`` 占位。
    """
    lowered = text.lower()
    joined = lowered
    if not lowered.isascii():
        # 仅自动生成非 ASCII 别名时才加载拼音词典，读文章的进程无需常驻词典。
        from pypinyin import lazy_pinyin

        joined = "-".join(part for part in lazy_pinyin(lowered) if part.strip())
    return re.sub(r"[^a-z0-9]+", "-", joined).strip("-")[:SLUG_BASE_MAX_LENGTH].strip("-")


def _slug_token() -> str:
    """slug 的短随机后缀（6 位十六进制）。"""
    return secrets.token_hex(3)


async def _generate_post_slug(db: AsyncSession, title: str) -> str:
    """slug = 标题转换 + 短随机 token。

    后缀用随机 token 而不是 ``-2`` 计数器：同标题文章的 URL 彼此无关，
    也不向外泄漏「这是同类标题的第几篇」。
    """
    base = await asyncio.to_thread(_slugify, title) or "post"
    for _ in range(_SLUG_TOKEN_ATTEMPTS):
        slug = f"{base}-{_slug_token()}"
        if not await repo.slug_exists(db, slug):
            return slug
    raise BizError(ErrorCode.INTERNAL_ERROR, "无法生成唯一 slug，请稍后重试")


async def _generate_taxonomy_slug(db: AsyncSession, name: str, kind: str) -> str:
    base = await asyncio.to_thread(_slugify, name) or kind
    for _ in range(_SLUG_TOKEN_ATTEMPTS):
        slug = f"{base}-{_slug_token()}"
        existing = (
            await repo.get_category_by_slug(db, slug)
            if kind == "category"
            else await repo.get_tag_by_slug(db, slug)
        )
        if existing is None:
            return slug
    raise BizError(ErrorCode.INTERNAL_ERROR, "无法生成唯一 slug，请稍后重试")


# ---------------- 分类与标签 ----------------


async def list_categories(db: AsyncSession) -> list[dict[str, Any]]:
    return [_category_out(item) for item in await repo.list_categories(db)]  # type: ignore[misc]


async def list_categories_with_counts(db: AsyncSession) -> list[dict[str, Any]]:
    """后台管理用：分类 + 各自文章数。一次聚合查询，不逐行查。"""
    counts = await repo.list_category_usage_counts(db)
    return [
        {
            "id": item.id,
            "name": item.name,
            "slug": item.slug,
            "post_count": counts.get(item.id, 0),
        }
        for item in await repo.list_categories(db)
    ]


async def create_category(db: AsyncSession, payload: CategoryCreate) -> dict[str, Any]:
    """新建分类，**幂等**：同名（忽略大小写）已存在时直接返回它。

    为什么必须幂等：唯一约束只在 ``slug`` 上，而 slug 由名称推导——中文名兜底成
    随机串（``category-a3f9c1``）、英文名冲突时自动加后缀（``python`` → ``python-2``），
    两条路径都**不会报错**。于是「新建一个已存在的分类」永远成功，列表里出现两个
    同名项：用户不知道该勾哪个，文章也被打散到两处。而用户的本意是「我要用这个
    分类」——返回已有项才是对的。
    """
    name = payload.name
    existing = await repo.get_category_by_name(db, name)
    if existing is not None:
        return _category_out(existing)  # type: ignore[return-value]

    slug = payload.slug or await _generate_taxonomy_slug(db, name, "category")
    if await repo.get_category_by_slug(db, slug) is not None:
        raise BizError(ErrorCode.CATEGORY_SLUG_CONFLICT)
    category = Category(name=name, slug=slug)
    await repo.add_category(db, category)
    await db.commit()
    await db.refresh(category)
    return _category_out(category)  # type: ignore[return-value]


async def update_category(
    db: AsyncSession, category_id: int, payload: CategoryUpdate
) -> dict[str, Any]:
    """改名 / 改 slug。

    **改名不会自动重算 slug**：slug 是 URL 里的标识，跟着名字变会让已发出的链接
    全部 404。想改 slug 就显式传。
    """
    category = await repo.get_category(db, category_id)
    if category is None:
        raise BizError(ErrorCode.CATEGORY_NOT_FOUND)
    if payload.name is None and payload.slug is None:
        raise BizError(ErrorCode.PARAM_INVALID, "没有需要更新的字段")

    if payload.name is not None:
        clash = await repo.get_category_by_name(db, payload.name)
        if clash is not None and clash.id != category.id:
            # 不静默合并：合并会牵动文章关联，必须由用户显式走「合并」并确认
            raise BizError(ErrorCode.CATEGORY_NAME_CONFLICT)
        category.name = payload.name

    if payload.slug is not None:
        clash = await repo.get_category_by_slug(db, payload.slug)
        if clash is not None and clash.id != category.id:
            raise BizError(ErrorCode.CATEGORY_SLUG_CONFLICT)
        category.slug = payload.slug

    await db.commit()
    await db.refresh(category)
    return _category_out(category)  # type: ignore[return-value]


async def delete_category(db: AsyncSession, category_id: int, *, force: bool = False) -> None:
    """删除分类。

    被文章使用时先抛 409 并带上数量，前端确认后带 ``force`` 重试——避免一次误点
    就把几十篇文章的分类清空。删除后这些文章的 ``category_id`` 由外键
    ``ON DELETE SET NULL`` 自动置空（变成「未分类」）。
    """
    category = await repo.get_category(db, category_id)
    if category is None:
        raise BizError(ErrorCode.CATEGORY_NOT_FOUND)

    used = await repo.count_posts_for_category(db, category_id)
    if used and not force:
        raise BizError(
            ErrorCode.CATEGORY_IN_USE,
            f"该分类下还有 {used} 篇文章，删除后它们会变成「未分类」",
            detail={"post_count": used},
        )

    await db.delete(category)
    await db.commit()


async def list_tags(db: AsyncSession) -> list[dict[str, Any]]:
    return [_tag_out(item) for item in await repo.list_tags(db)]


async def list_tags_with_counts(db: AsyncSession) -> list[dict[str, Any]]:
    """后台管理用：标签 + 各自文章数。"""
    counts = await repo.list_tag_usage_counts(db)
    return [
        {
            "id": item.id,
            "name": item.name,
            "slug": item.slug,
            "post_count": counts.get(item.id, 0),
        }
        for item in await repo.list_tags(db)
    ]


async def create_tag(db: AsyncSession, payload: TagCreate) -> dict[str, Any]:
    """新建标签，**幂等**（理由见 ``create_category``）。"""
    name = payload.name
    existing = await repo.get_tag_by_name(db, name)
    if existing is not None:
        return _tag_out(existing)  # type: ignore[return-value]

    slug = payload.slug or await _generate_taxonomy_slug(db, name, "tag")
    if await repo.get_tag_by_slug(db, slug) is not None:
        raise BizError(ErrorCode.TAG_SLUG_CONFLICT)
    tag = Tag(name=name, slug=slug)
    await repo.add_tag(db, tag)
    await db.commit()
    await db.refresh(tag)
    return _tag_out(tag)


async def update_tag(db: AsyncSession, tag_id: int, payload: TagUpdate) -> dict[str, Any]:
    """改名 / 改 slug（同 ``update_category``：改名不动 slug）。"""
    tag = await repo.get_tag(db, tag_id)
    if tag is None:
        raise BizError(ErrorCode.TAG_NOT_FOUND)
    if payload.name is None and payload.slug is None:
        raise BizError(ErrorCode.PARAM_INVALID, "没有需要更新的字段")

    if payload.name is not None:
        clash = await repo.get_tag_by_name(db, payload.name)
        if clash is not None and clash.id != tag.id:
            raise BizError(ErrorCode.TAG_NAME_CONFLICT)
        tag.name = payload.name

    if payload.slug is not None:
        clash = await repo.get_tag_by_slug(db, payload.slug)
        if clash is not None and clash.id != tag.id:
            raise BizError(ErrorCode.TAG_SLUG_CONFLICT)
        tag.slug = payload.slug

    await db.commit()
    await db.refresh(tag)
    return _tag_out(tag)


async def delete_tag(db: AsyncSession, tag_id: int, *, force: bool = False) -> None:
    """删除标签（被使用时与 ``delete_category`` 同样的两次确认机制）。

    关联行由 ``post_tags`` 的外键 ``ON DELETE CASCADE`` 自动清理。
    """
    tag = await repo.get_tag(db, tag_id)
    if tag is None:
        raise BizError(ErrorCode.TAG_NOT_FOUND)

    used = await repo.count_posts_for_tag(db, tag_id)
    if used and not force:
        raise BizError(
            ErrorCode.TAG_IN_USE,
            f"该标签还被 {used} 篇文章使用，删除后这些文章会失去此标签",
            detail={"post_count": used},
        )

    await db.delete(tag)
    await db.commit()


async def merge_tag(db: AsyncSession, tag_id: int, target_id: int) -> dict[str, Any]:
    """把 ``tag_id`` 并入 ``target_id``，源标签随后被删除。

    这是清理**已存在的重复标签**的唯一优雅方式：不必逐篇文章改标签，
    关联整体转移；「两边都打过」的文章也不会留下重复关联。
    """
    if tag_id == target_id:
        raise BizError(ErrorCode.PARAM_INVALID, "不能把标签合并到它自己")

    if await repo.get_tag(db, tag_id) is None:
        raise BizError(ErrorCode.TAG_NOT_FOUND)
    target = await repo.get_tag(db, target_id)
    if target is None:
        raise BizError(ErrorCode.TAG_NOT_FOUND)

    await repo.merge_tag_into(db, tag_id, target_id)
    await db.commit()
    await db.refresh(target)
    return _tag_out(target)  # type: ignore[return-value]


async def list_published_post_ids_for_category(db: AsyncSession, category_id: int) -> list[int]:
    return await repo.list_published_post_ids_for_category(db, category_id)


async def list_published_post_ids_for_tag(db: AsyncSession, tag_id: int) -> list[int]:
    return await repo.list_published_post_ids_for_tag(db, tag_id)


async def _validate_taxonomy_refs(
    db: AsyncSession, *, category_id: int | None, tag_ids: list[int]
) -> None:
    if category_id is not None and await repo.get_category(db, category_id) is None:
        raise BizError(ErrorCode.CATEGORY_NOT_FOUND)
    if tag_ids:
        found = await repo.get_tags_by_ids(db, tag_ids)
        if len(found) != len(set(tag_ids)):
            raise BizError(ErrorCode.TAG_NOT_FOUND)


# ---------------- 文章 CRUD ----------------


async def create_post(db: AsyncSession, payload: PostCreate) -> dict[str, Any]:
    await _validate_taxonomy_refs(db, category_id=payload.category_id, tag_ids=payload.tag_ids)

    slug = payload.slug or await _generate_post_slug(db, payload.title)
    if await repo.slug_exists(db, slug):
        raise BizError(ErrorCode.POST_SLUG_CONFLICT)

    now = utc_now_naive()
    post = Post(
        title=payload.title,
        slug=slug,
        summary=payload.summary or derive_summary(payload.content) or None,
        content=payload.content,
        cover=payload.cover,
        category_id=payload.category_id,
        status=int(PostStatus.DRAFT),
        published_at=None,
        created_at=now,
        updated_at=now,
    )
    db.add(post)
    await db.flush()
    await repo.replace_post_tags(db, post.id, payload.tag_ids)
    await db.commit()
    await db.refresh(post)
    return await _detail_payload(db, post)


async def list_revisions(db: AsyncSession, post_id: int) -> list[dict[str, Any]]:
    return [
        {"id": row.id, "title": row.title, "created_at": to_iso8601(row.created_at)}
        for row in await repo.list_revisions(db, post_id)
    ]


async def get_revision(db: AsyncSession, post_id: int, revision_id: int) -> dict[str, Any]:
    row = await repo.get_revision(db, post_id, revision_id)
    if row is None:
        raise BizError(ErrorCode.POST_NOT_FOUND)
    snapshot: dict[str, Any] = json.loads(row.snapshot)
    return snapshot


async def update_post(db: AsyncSession, post_id: int, payload: PostUpdate) -> dict[str, Any]:
    post = await repo.get_post(db, post_id, lock=True)
    if post is None:
        raise BizError(ErrorCode.POST_NOT_FOUND)

    values = extract_patch(payload, require_non_empty=False, not_null_fields=("title", "content"))
    tag_ids = values.pop("tag_ids", None)

    if "slug" in values:
        if values["slug"] is None:
            # 清空 slug 的语义是「按标题重新生成」
            values["slug"] = await _generate_post_slug(db, values.get("title") or post.title)
        else:
            values["slug"] = normalize_slug(values["slug"])
        if await repo.slug_exists(db, values["slug"], exclude_id=post_id):
            raise BizError(ErrorCode.POST_SLUG_CONFLICT)

    if "category_id" in values:
        await _validate_taxonomy_refs(db, category_id=values["category_id"], tag_ids=[])
    if tag_ids is not None:
        await _validate_taxonomy_refs(db, category_id=None, tag_ids=tag_ids)

    previous = await _detail_payload(db, post)
    tags_changed = tag_ids is not None and set(tag_ids) != {t["id"] for t in previous["tags"]}
    if tags_changed or any(getattr(post, key) != val for key, val in values.items()):
        await repo.save_revision(db, post, json.dumps(previous, ensure_ascii=False))
    apply_patch(post, values)

    # 正文变更且摘要为空时自动补一个，避免列表页出现空白摘要
    if "content" in values and not post.summary:
        post.summary = derive_summary(post.content) or None

    if tag_ids is not None:
        await repo.replace_post_tags(db, post_id, tag_ids)

    await db.commit()
    await db.refresh(post)
    return await _detail_payload(db, post)


async def set_post_status(
    db: AsyncSession,
    post_id: int,
    status: int,
    *,
    auto_share: bool = False,
    published_at: datetime | None = None,
) -> dict[str, Any]:
    post = await repo.get_post(db, post_id)
    if post is None:
        raise BizError(ErrorCode.POST_NOT_FOUND)

    target = PostStatus(status)
    # published_at 一旦写入就不会被清空（转草稿也保留），因此它为空即代表
    # 「从未发布过」。自动分享只在真正首次发布时触发，避免转草稿后再发布时刷屏。
    first_publish = post.published_at is None
    post.status = int(target)
    if target is PostStatus.PUBLISHED:
        if published_at is not None:
            # 后台显式指定发布时间：设成未来就是**定时发布**，到点自动对外可见
            # （公开查询带 `published_at <= 现在`，不需要调度器）
            post.published_at = _to_naive_utc(published_at)
        elif first_publish:
            # 同样截断到秒：不截断的话 MySQL 会四舍五入到下一秒，
            # 刚发布的文章会短暂地「还没到发布时间」
            post.published_at = _to_naive_utc(utc_now_naive())
    post.updated_at = utc_now_naive()

    # 规划书 9.7：新博客发布时可选自动发一条分享。
    # 定时发布也会在此刻就发出去——没有调度器就没法等到「到点」再发；
    # 链接提前存在、但文章到点前是 404，可接受。
    if auto_share and target is PostStatus.PUBLISHED and first_publish:
        await share_service.create_auto_share(db, title=post.title, url=post_url(post.slug))

    await db.commit()
    await db.refresh(post)
    return await _detail_payload(db, post)


async def delete_post(db: AsyncSession, post_id: int) -> None:
    post = await repo.get_post(db, post_id)
    if post is None:
        raise BizError(ErrorCode.POST_NOT_FOUND)

    # 先把图片 URL 收集起来：删完就查不到正文了
    urls = cleanup.collect_urls_from(post.cover, post.content)

    await repo.replace_post_tags(db, post_id, [])
    await db.delete(post)
    await db.commit()

    # **commit 之后**才清磁盘：此时这篇文章不再算「引用者」，只有别处也没引用的
    # 图片才会被真正删掉（规划书 196 行「内容删除时清理关联图片」）
    await cleanup.remove_unreferenced(db, urls)


# ---------------- 与生活分享的桥接（规划书 9.7） ----------------


def share_to_markdown(content: str, images: list[str]) -> str:
    """把分享内容转成 Markdown 正文。

    分享是纯文本，本身就是合法的 Markdown；图片按 Markdown 图片语法追加到末尾。
    """
    parts: list[str] = []
    if content.strip():
        parts.append(content.strip())
    if images:
        parts.append("\n\n".join(f"![图片]({url})" for url in images))
    return "\n\n".join(parts)


async def create_post_from_share(db: AsyncSession, payload: PostFromShareRequest) -> dict[str, Any]:
    """把一条分享转成博客草稿（规划书 9.7：补充标题、分类后发布）。

    正文与封面由分享内容生成，忽略请求里的 ``content`` / ``cover``；
    草稿状态与 slug 生成复用 ``create_post``。
    """
    share = await share_service.get_share_model(db, payload.share_id)
    content = share_to_markdown(share.content, list(share.images or []))

    return await create_post(
        db,
        PostCreate(
            title=payload.title,
            slug=payload.slug,
            summary=None,  # 交给 create_post 从正文自动提取
            content=content,
            cover=None,
            category_id=payload.category_id,
            tag_ids=payload.tag_ids,
        ),
    )


# ---------------- 读取 ----------------


async def list_posts(
    db: AsyncSession,
    params: PageParams,
    *,
    category_slug: str | None = None,
    tag_slug: str | None = None,
    statuses: Sequence[PostStatus] | None = None,
    default_sort: str = "published_at",
    visible_only: bool = False,
) -> tuple[list[dict[str, Any]], int]:
    """文章列表。

    ``statuses=None`` 表示不过滤状态（后台用）。
    ``visible_only=True`` 额外要求「已到发布时间」——公开端点必须传，
    否则定时发布的文章会提前出现在列表里。
    """
    category_id = None
    if category_slug:
        category = await repo.get_category_by_slug(db, category_slug)
        if category is None:
            raise BizError(ErrorCode.CATEGORY_NOT_FOUND)
        category_id = category.id

    tag_id = None
    if tag_slug:
        tag = await repo.get_tag_by_slug(db, tag_slug)
        if tag is None:
            raise BizError(ErrorCode.TAG_NOT_FOUND)
        tag_id = tag.id

    stmt = repo.build_post_query(
        statuses=statuses,
        category_id=category_id,
        tag_id=tag_id,
        keyword=params.keyword,
        visible_only=visible_only,
        # 列表只出 _brief，正文不进 SELECT（每页 20 篇 × 几百 KB 不值得拉）
        with_content=False,
    )

    field, order = params.resolve_sort(repo.POST_SORT_FIELDS, default_sort)
    column = repo.POST_SORT_FIELDS[field]
    # 追加 id 作为次级排序键：MySQL 的 DATETIME 默认精度为 0 位小数，
    # 同一秒内创建的多篇记录主排序键相同，只按它排序结果不确定。
    primary = column.desc if order == "desc" else column.asc
    tiebreaker = Post.id.desc if order == "desc" else Post.id.asc
    stmt = stmt.order_by(primary(), tiebreaker())

    rows, total = await paginate(db, stmt, params)
    categories, tags_by_post = await repo.load_taxonomy(db, rows)
    items = [
        _brief(post, categories.get(post.category_id or -1), tags_by_post.get(post.id, []))
        for post in rows
    ]
    return items, total


async def get_post_detail(
    db: AsyncSession, slug: str, *, include_drafts: bool = False
) -> dict[str, Any]:
    post = await repo.get_post_by_slug(db, slug)
    if post is None:
        raise BizError(ErrorCode.POST_NOT_FOUND)
    if not include_drafts and not is_publicly_visible(post):
        # 草稿、以及**还没到发布时间的定时文章**，对访客都等同于不存在，
        # 统一返回 404（不泄漏存在性）
        raise BizError(ErrorCode.POST_NOT_FOUND)

    # 阅读数：公开详情原子自增，响应里返回含本次访问的新值。
    # 走不到这里就（草稿 / 后台预览 / sitemap / RSS）不计数。
    payload, tags = await _detail_payload_with_tags(db, post)
    payload["views"] = await repo.increment_views(db, post.id)
    # 相邻文章只在公开详情里带：后台编辑页用不上，白多两次查询。
    # `prev` 是**列表里上面那篇**（更新），`next` 是下面那篇（更旧）——
    # 与列表按 published_at DESC 的顺序一致，读者来回翻不会迷失方向。
    older, newer = await repo.get_neighbor_posts(db, post)
    payload["prev"] = _neighbor_brief(newer)
    payload["next"] = _neighbor_brief(older)

    # 相关文章：按共同标签数推荐，直接复用前面装好的标签。
    related = await repo.list_related_posts(db, post, [tag.id for tag in tags])
    payload["related"] = [_neighbor_brief(item) for item in related]
    return payload


async def get_post_for_admin(db: AsyncSession, post_id: int) -> dict[str, Any]:
    post = await repo.get_post(db, post_id)
    if post is None:
        raise BizError(ErrorCode.POST_NOT_FOUND)
    return await _detail_payload(db, post)


# ---------------- 归档 ----------------


async def list_archive(db: AsyncSession) -> list[dict[str, int]]:
    rows = await repo.count_published_by_year(db)
    return [{"year": year, "total": total} for year, total in rows]


async def list_archive_grouped(db: AsyncSession) -> list[dict[str, Any]]:
    """归档页用：按年份分组的全部已发布文章。

    为什么单独做一个接口，而不是让前端逐年调 ``/archive/{year}``：归档页现在**默认
    全部展开**，逐年取会变成「有几年就发几次请求」，首屏要等最慢的那个。

    每篇只带 ``slug``/``title``/``published_at``——归档页不显示摘要、封面、分类标签，
    复用 ``_brief`` 会让响应体大好几倍（那些字段占了绝大部分体积）。
    """
    posts = await repo.list_published_entries(db, with_content=False)
    grouped: dict[int, list[dict[str, Any]]] = {}
    for post in posts:
        if post.published_at is None:
            # 查询条件已排除 NULL，这里只是给类型收窄
            continue
        grouped.setdefault(post.published_at.year, []).append(
            {
                "slug": post.slug,
                "title": post.title,
                "published_at": to_iso8601(post.published_at),
            }
        )
    # 年份倒序（最近的在最前），与列表页一致；年内顺序继承查询的 published_at desc
    return [
        {"year": year, "total": len(items), "posts": items}
        for year, items in sorted(grouped.items(), reverse=True)
    ]


async def list_posts_in_year(db: AsyncSession, year: int) -> list[dict[str, Any]]:
    posts = await repo.list_published_in_year(db, year)
    categories, tags_by_post = await repo.load_taxonomy(db, posts)
    return [
        _brief(post, categories.get(post.category_id or -1), tags_by_post.get(post.id, []))
        for post in posts
    ]


async def list_feed_entries(db: AsyncSession, *, limit: int = 20) -> list[Post]:
    """RSS 与 sitemap 用的已发布文章列表。"""
    return await repo.list_published_entries(db, limit=limit, with_content=False)


async def list_sitemap_entries(db: AsyncSession) -> list[Post]:
    return await repo.list_published_entries(db, with_content=False)
