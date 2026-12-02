"""搜索与索引同步（规划书第十二章）。

职责：

- **检索**：聚合搜索（博客 / 题目 / 可选动态），结果按类型分组；
- **同步**：写入 MySQL 后由后台任务把文档推给引擎，并轮询任务直到完成；
- **兜底**：全量重建（供每日凌晨定时调用），以及索引状态查询。

三条不可动摇的约束：

1. **搜索失败不能影响主流程**。索引推送走后台任务并吞掉异常只记日志；
   博客照常能写，只是搜不到。
2. **只索引已发布的文章**。草稿进索引等于把未完成内容放到公网搜索里。
3. **题目检索必须限定在某一场考试内**，且该考试处于开放状态。
   考题在开考前是保密的，若允许跨考试检索，任何人都能把别人的卷子搜出来。

> **对分层约定的一处有意例外**：本模块直接使用各域的 repository 做**只读**查询来
> 构造索引文档。原因是「文档形状」的知识必须集中在一个地方，若把它拆到三个域里，
> 每个域都要知道索引字段与过滤属性。这里不调用任何 service，因而不触发业务逻辑、
> 不写数据。已在 docs/plan.md 附录 A 记录（D36）。
"""

from __future__ import annotations

import html
import re
from collections.abc import Sequence
from typing import Any, Literal

from fastapi import BackgroundTasks
from loguru import logger
from sqlalchemy.ext.asyncio import AsyncSession

from app.core import accel
from app.core.config import settings
from app.core.database import SessionLocal
from app.core.errors import BizError, ErrorCode
from app.modules.blog import repository as blog_repo
from app.modules.blog import service as blog_service
from app.modules.blog.models import Post, PostStatus
from app.modules.exam import repository as exam_repo
from app.modules.exam.models import Exam
from app.modules.search import indexes
from app.modules.search.provider import get_provider, require_provider
from app.modules.share import repository as share_repo

SearchKind = Literal["all", "post", "question", "share"]

#: 单次检索每类最多返回多少条与分页最大偏移量
DEFAULT_LIMIT = 10
MAX_LIMIT = 50
MAX_OFFSET = 1000

#: 推送后等待任务落地的最长时间（毫秒）。后台任务里等，不阻塞响应。
TASK_WAIT_MS = 3000


# ---------------- 传输 ----------------


async def upsert_documents(index: str, documents: Sequence[dict[str, Any]]) -> bool:
    """推送文档并等任务落地。返回是否成功；失败只记日志。"""
    provider = get_provider()
    if provider is None or not documents:
        return False
    try:
        task_uid = await provider.upsert(index, list(documents))
        if task_uid is not None:
            result = await provider.wait(task_uid, timeout_ms=TASK_WAIT_MS)
            if result.get("status") != "succeeded":
                logger.warning("索引 {} 写入任务未成功：{}", index, result)
                return False
        return True
    except Exception:
        logger.warning("索引 {} 写入失败（不影响主流程）", index, exc_info=True)
        return False


async def delete_documents(index: str, document_ids: Sequence[str]) -> bool:
    provider = get_provider()
    if provider is None or not document_ids:
        return False
    try:
        task_uid = await provider.delete(index, list(document_ids))
        if task_uid is not None:
            await provider.wait(task_uid, timeout_ms=TASK_WAIT_MS)
        return True
    except Exception:
        logger.warning("索引 {} 删除失败（不影响主流程）", index, exc_info=True)
        return False


async def delete_by_filter(index: str, filter: str) -> bool:
    provider = get_provider()
    if provider is None:
        return False
    try:
        task_uid = await provider.delete_by_filter(index, filter)
        if task_uid is not None:
            await provider.wait(task_uid, timeout_ms=TASK_WAIT_MS)
        return True
    except Exception:
        logger.warning("索引 {} 条件删除失败（不影响主流程）", index, exc_info=True)
        return False


# ---------------- 文档装配 ----------------


async def _post_document(db: AsyncSession, post_id: int) -> dict[str, Any] | None:
    post = await blog_repo.get_post(db, post_id)
    # 用 blog 的公开可见性判断：草稿、以及**还没到发布时间的定时文章**都不该进索引
    # （否则会在搜索里提前暴露）
    if post is None or not blog_service.is_publicly_visible(post):
        return None
    categories, tags = await blog_repo.load_taxonomy(db, [post])
    category = categories.get(post.category_id) if post.category_id is not None else None
    return indexes.post_document(
        post,
        tags=[tag.name for tag in tags.get(post.id, [])],
        category_name=category.name if category else None,
    )


async def _question_document(db: AsyncSession, question: Any, *, exam_title: str) -> dict[str, Any]:
    return indexes.question_document(question, exam_title=exam_title)


async def _exam_title(db: AsyncSession, exam_id: int) -> str:
    exam = await exam_repo.get_exam(db, exam_id)
    return exam.title if exam is not None else ""


# ---------------- 单文档同步 ----------------


async def sync_post(db: AsyncSession, post_id: int) -> bool:
    """同步一篇文章：已发布则写入，草稿或已删除则从索引移除。"""
    document = await _post_document(db, post_id)
    if document is None:
        return await delete_documents(indexes.POSTS_INDEX, [str(post_id)])
    return await upsert_documents(indexes.POSTS_INDEX, [document])


async def sync_question(db: AsyncSession, question_id: int) -> bool:
    question = await exam_repo.get_question(db, question_id)
    if question is None:
        return await delete_documents(indexes.QUESTIONS_INDEX, [str(question_id)])
    document = indexes.question_document(
        question, exam_title=await _exam_title(db, question.exam_id)
    )
    return await upsert_documents(indexes.QUESTIONS_INDEX, [document])


async def sync_exam_questions(db: AsyncSession, exam_id: int) -> int:
    """整场考试的题目一起重推（导入题目后调用），返回推送条数。

    **先按 ``exam_id`` 清掉旧文档再写入**：导入可以带 ``replace``，
    只 upsert 会让被替换掉的题永远留在索引里（直到下一次全量重建）。
    """
    questions = await exam_repo.list_questions(db, exam_id)
    await delete_by_filter(indexes.QUESTIONS_INDEX, f"exam_id = {exam_id}")
    if not questions:
        return 0
    title = await _exam_title(db, exam_id)
    documents = [indexes.question_document(item, exam_title=title) for item in questions]
    await upsert_documents(indexes.QUESTIONS_INDEX, documents)
    return len(documents)


async def drop_exam_questions(exam_id: int) -> bool:
    """把整场考试的题目从索引里摘掉（考试被删除或进回收站时）。"""
    return await delete_by_filter(indexes.QUESTIONS_INDEX, f"exam_id = {exam_id}")


async def sync_share(db: AsyncSession, share_id: int) -> bool:
    if not settings.SEARCH_INDEX_SHARES:
        return False
    share = await share_repo.get_share(db, share_id)
    if share is None:
        return await delete_documents(indexes.SHARES_INDEX, [str(share_id)])
    return await upsert_documents(indexes.SHARES_INDEX, [indexes.share_document(share)])


async def drop_question(question_id: int) -> bool:
    return await delete_documents(indexes.QUESTIONS_INDEX, [str(question_id)])


# ---------------- 后台任务包装 ----------------


def _enabled() -> bool:
    return get_provider() is not None


async def _run_post_job(post_id: int) -> None:
    # 后台任务在响应之后执行，请求级的会话可能已关闭，因此自己开一个
    async with SessionLocal() as session:
        await sync_post(session, post_id)


async def _run_posts_job(post_ids: list[int]) -> None:
    if not post_ids:
        return
    async with SessionLocal() as session:
        for post_id in post_ids:
            await sync_post(session, post_id)


async def _run_question_job(exam_id: int, question_id: int | None) -> None:
    async with SessionLocal() as session:
        if question_id is not None:
            await sync_question(session, question_id)
        else:
            await sync_exam_questions(session, exam_id)


async def _run_share_job(share_id: int) -> None:
    async with SessionLocal() as session:
        await sync_share(session, share_id)


async def _run_drop_exam_job(exam_id: int) -> None:
    await drop_exam_questions(exam_id)


def schedule_post_sync(background: BackgroundTasks, post_id: int) -> None:
    """把「同步这篇文章」挂到后台任务。未启用搜索时什么都不做。"""
    if not _enabled():
        return
    background.add_task(_run_post_job, post_id)


def schedule_posts_sync(background: BackgroundTasks, post_ids: list[int]) -> None:
    """批量同步多篇文章（如分类/标签改名或合并后重推关联文章）。"""
    if not _enabled() or not post_ids:
        return
    background.add_task(_run_posts_job, list(dict.fromkeys(post_ids)))


def schedule_question_sync(
    background: BackgroundTasks, exam_id: int, *, question_id: int | None = None
) -> None:
    """同步题目。给 ``question_id`` 时只同步一道，否则整场重推。"""
    if not _enabled():
        return
    background.add_task(_run_question_job, exam_id, question_id)


def schedule_share_sync(background: BackgroundTasks, share_id: int) -> None:
    if not _enabled() or not settings.SEARCH_INDEX_SHARES:
        return
    background.add_task(_run_share_job, share_id)


def schedule_exam_questions_drop(background: BackgroundTasks, exam_id: int) -> None:
    """考试被删除或进回收站时，把它的题目从索引里摘掉。

    考试进了回收站就不再开放，题目自然不该还能被搜到；
    还原时再走 ``schedule_question_sync`` 推回去。
    """
    if not _enabled():
        return
    background.add_task(_run_drop_exam_job, exam_id)


# ---------------- 检索 ----------------


def _clamp(limit: int) -> int:
    return max(1, min(int(limit), MAX_LIMIT))


def _clamp_offset(offset: int) -> int:
    return max(0, min(int(offset), MAX_OFFSET))


async def _query_index(
    index: str, keyword: str, *, limit: int, offset: int = 0, filter: str | None = None
) -> tuple[list[dict[str, Any]], int]:
    """查一个索引，返回 ``(命中列表, 总命中数)``。

    引擎挂了要返回业务错误（``SEARCH_UNAVAILABLE``）而不是 500：
    搜索是锦上添花的功能，它坏了不该让前端看到「服务端错误」这种无从下手的提示。
    """
    provider = require_provider()
    try:
        search_page = getattr(provider, "search_page", None)
        if callable(search_page):
            hits, total = await search_page(
                index, keyword, limit=limit, offset=offset, filter=filter
            )
            return list(hits), int(total)
        hits = await provider.search(index, keyword, limit=limit, filter=filter)
        return hits, len(hits)
    except Exception as exc:
        logger.warning("检索索引 {} 失败", index, exc_info=True)
        raise BizError(ErrorCode.SEARCH_UNAVAILABLE, "搜索服务暂不可用") from exc


def _hit(document: dict[str, Any]) -> dict[str, Any]:
    """整理单条命中：把引擎内部字段摘掉，只留前端要用的。

    标题与片段优先取 ``_formatted`` 里的版本——那是带高亮标记的；
    取纯文本会让「命中在哪里」这件事看不出来（引擎已经在算了，丢掉很可惜）。
    前端会用 DOMPurify 只放行 ``<em>``，因此这里可以安全地带上标记。
    """
    formatted = document.get("_formatted") or {}
    return {
        "id": document.get("id"),
        "title": (
            formatted.get("title")
            or formatted.get("stem")
            or document.get("title")
            or document.get("stem")
            or ""
        ),
        "snippet": formatted.get("content") or formatted.get("summary") or "",
        "slug": document.get("slug"),
        "tags": document.get("tags") or document.get("knowledge_tags") or [],
        "category_name": document.get("category_name") or "",
        "published_at": document.get("published_at"),
        "exam_id": document.get("exam_id"),
        "exam_title": document.get("exam_title"),
        "order_no": document.get("order_no"),
        "type": document.get("type"),
        "type_label": document.get("type_label"),
        "stem": document.get("stem"),
        "score": document.get("score"),
        "created_at": document.get("created_at"),
        "mood": document.get("mood"),
    }


async def search(
    db: AsyncSession,
    query: str,
    *,
    kind: SearchKind = "all",
    exam_token: str | None = None,
    limit: int = DEFAULT_LIMIT,
    offset: int = 0,
) -> dict[str, Any]:
    """聚合搜索（规划书第十二章）。

    ``kind=question`` 时必须给 ``exam_token``：考题在开考前保密，
    不允许跨考试检索（附录 A 的 D37）。

    **引擎不可用时降级到 SQL**：Meilisearch 是可选组件（默认关闭时
    ``require_provider()`` 直接 503），整站搜索因此完全不能用——对个人博客
    来说，「搜不到」比「结果排序不够聪明」严重得多。降级只搜文章标题/摘要/正文，
    响应里带 ``degraded: true`` 让前端把话说清楚。
    """
    keyword = query.strip()
    if not keyword:
        raise BizError(ErrorCode.PARAM_INVALID, "搜索关键词不能为空")
    size = _clamp(limit)
    clamped_offset = _clamp_offset(offset)

    try:
        groups = await _search_via_index(
            db, keyword, kind=kind, exam_token=exam_token, size=size, offset=clamped_offset
        )
        degraded = False
    except BizError as exc:
        # BizError 把 code 归一成 int，不能用 `is` 比枚举成员
        if int(exc.code) != int(ErrorCode.SEARCH_UNAVAILABLE):
            raise
        # 题目与动态没有对应的 SQL 检索口径（题目必须按考试隔离），降级只覆盖文章
        groups = (
            await _search_posts_via_sql(db, keyword, size=size, offset=clamped_offset)
            if kind in ("all", "post")
            else []
        )
        degraded = True

    return {
        "query": keyword,
        "kind": kind,
        "limit": size,
        "offset": clamped_offset,
        "total": sum(group["total"] for group in groups),
        "groups": [group for group in groups if group["items"]],
        "degraded": degraded,
    }


async def _search_via_index(
    db: AsyncSession,
    keyword: str,
    *,
    kind: SearchKind,
    exam_token: str | None,
    size: int,
    offset: int = 0,
) -> list[dict[str, Any]]:
    """走 Meilisearch 的正常路径；引擎不可用时抛 ``SEARCH_UNAVAILABLE``。"""
    exam: Exam | None = None
    if kind in ("all", "question"):
        # 先做参数与考试权限校验，再看引擎是否可用——否则引擎关闭时会把非法请求错走成降级
        if kind == "question" and not exam_token:
            raise BizError(
                ErrorCode.PARAM_INVALID,
                "检索题目需要提供 exam_token（考试题目仅在对应考试内可搜）",
            )
        if exam_token:
            exam = await _require_open_exam(db, exam_token)

    require_provider()
    groups: list[dict[str, Any]] = []

    if kind in ("all", "post"):
        hits, total_hits = await _query_index(
            indexes.POSTS_INDEX,
            keyword,
            limit=size,
            offset=offset,
            filter=f"status = {int(PostStatus.PUBLISHED)}",
        )
        groups.append(
            {
                "type": "post",
                "label": "博客文章",
                "total": total_hits,
                "items": [_hit(item) for item in hits],
            }
        )

    if kind in ("all", "question") and exam is not None:
        hits, total_hits = await _query_index(
            indexes.QUESTIONS_INDEX,
            keyword,
            limit=size,
            offset=offset,
            filter=f"exam_id = {exam.id}",
        )
        groups.append(
            {
                "type": "question",
                "label": f"题目（{exam.title}）",
                "total": total_hits,
                "items": [_hit(item) for item in hits],
            }
        )

    if kind in ("all", "share") and settings.SEARCH_INDEX_SHARES:
        hits, total_hits = await _query_index(
            indexes.SHARES_INDEX, keyword, limit=size, offset=offset
        )
        groups.append(
            {
                "type": "share",
                "label": "生活分享",
                "total": total_hits,
                "items": [_hit(item) for item in hits],
            }
        )

    return groups


async def _require_open_exam(db: AsyncSession, token: str) -> Any:
    """复用考试模块的入口校验，保证「未开放就搜不到」与考生端口径一致。

    两道校验都要：``require_exam_for_take`` 只查存在与软删除，
    ``ensure_exam_open`` 才查未发布 / 未开始 / 已结束。
    另需限制仅刷题模式：正式考试的题干不得经公开搜索接口取得。
    """
    from app.modules.exam import submission_service
    from app.modules.exam.models import ExamMode

    exam = await submission_service.require_exam_for_take(db, token)
    submission_service.ensure_exam_open(exam)
    if int(exam.mode) != int(ExamMode.PRACTICE):
        # 用 EXAM_STATE_CONFLICT 而不是 PARAM_INVALID：这不是「参数写错了」，
        # 而是「这场考试的状态不允许这个操作」，与考生端的同名校验保持同一口径。
        raise BizError(ErrorCode.EXAM_STATE_CONFLICT, "仅刷题模式支持题目检索")
    return exam


# ---------------- 重建与状态 ----------------


async def rebuild(db: AsyncSession) -> dict[str, Any]:
    """全量重建索引（规划书第十二章的「每日凌晨兜底」）。

    先 ``ensure_indexes`` 再清空重推：只清不建会让设置停留在旧版本，
    只建不清会留下已删除文章的僵尸文档。
    """
    provider = require_provider()
    handled = await provider.ensure_indexes()

    counts: dict[str, int] = {}

    posts = await blog_repo.list_published_entries(db)
    categories, tags = await blog_repo.load_taxonomy(db, posts)
    documents = [
        indexes.post_document(
            post,
            tags=[tag.name for tag in tags.get(post.id, [])],
            category_name=(
                categories[post.category_id].name
                if post.category_id is not None and post.category_id in categories
                else None
            ),
        )
        for post in posts
    ]
    await provider.clear(indexes.POSTS_INDEX)
    await upsert_documents(indexes.POSTS_INDEX, documents)
    counts[indexes.POSTS_INDEX] = len(documents)

    questions = await exam_repo.list_all_questions(db)
    titles = {exam.id: exam.title for exam in await exam_repo.list_exams(db)}
    question_docs = [
        indexes.question_document(item, exam_title=titles.get(item.exam_id, ""))
        for item in questions
    ]
    await provider.clear(indexes.QUESTIONS_INDEX)
    await upsert_documents(indexes.QUESTIONS_INDEX, question_docs)
    counts[indexes.QUESTIONS_INDEX] = len(question_docs)

    if settings.SEARCH_INDEX_SHARES:
        shares = await share_repo.list_all_shares(db)
        share_docs = [indexes.share_document(item) for item in shares]
        await provider.clear(indexes.SHARES_INDEX)
        await upsert_documents(indexes.SHARES_INDEX, share_docs)
        counts[indexes.SHARES_INDEX] = len(share_docs)

    return {"indexes": handled, "documents": counts}


async def status() -> dict[str, Any]:
    """索引状态（后台用）：连通性、各索引文档数、是否启用分享索引。"""
    provider = get_provider()
    if provider is None:
        return {"enabled": False, "available": False}
    try:
        health = await provider.health()
        stats = await provider.stats()
    except Exception as exc:
        return {"enabled": True, "available": False, "error": str(exc)}
    return {
        "enabled": True,
        "available": bool(health),
        "indexes": stats.get("indexes", {}),
        "index_shares": settings.SEARCH_INDEX_SHARES,
    }


# ---------------- 降级：不依赖引擎的文章检索 ----------------


def _highlight(text: str, keyword: str) -> str:
    """把命中词包成 ``<em>``，其余部分转义。

    前端只用 DOMPurify 放行 ``<em>``，所以必须**先转义再插入标记**——
    反过来就等于把正文里的脚本原样送回浏览器。
    """
    rust_out = accel.highlight_html(text or "", keyword)
    if rust_out is not None:
        return rust_out
    escaped = html.escape(text or "")
    if not keyword:
        return escaped
    pattern = re.compile(re.escape(html.escape(keyword)), re.IGNORECASE)
    return pattern.sub(lambda match: f"<em>{match.group(0)}</em>", escaped)


def _snippet(content: str, keyword: str, *, width: int = 160) -> str:
    """取命中位置附近的一段纯文本（换行压成空格）。"""
    rust_out = accel.extract_snippet(content or "", keyword, width=width)
    if rust_out is not None:
        return rust_out
    text = " ".join((content or "").split())
    if not text:
        return ""
    if not keyword:
        return text[:width]
    position = text.lower().find(keyword.lower())
    if position < 0:
        return text[:width]
    start = max(0, position - width // 3)
    return text[start : start + width]


async def _search_posts_via_sql(
    db: AsyncSession, keyword: str, *, size: int, offset: int = 0
) -> list[dict[str, Any]]:
    """没有 Meilisearch 时的文章检索：标题 / 摘要 / 正文三处 LIKE。

    只覆盖文章：题目必须按考试隔离、动态的分组口径也依赖索引，
    在 SQL 里各写一套等于维护第二份语义。降级时把这件事如实告诉前端
    （响应里的 ``degraded``），而不是假装搜索结果完整。
    """
    from sqlalchemy import func, or_, select

    from app.core.utils import to_iso8601

    escaped = keyword.replace("\\", "\\\\").replace("%", "\\%").replace("_", "\\_")
    pattern = f"%{escaped}%"
    where_clause = (
        *blog_repo.published_conditions(),
        or_(
            Post.title.like(pattern, escape="\\"),
            Post.summary.like(pattern, escape="\\"),
            Post.content.like(pattern, escape="\\"),
        ),
    )
    total = int(
        (await db.execute(select(func.count()).select_from(Post).where(*where_clause))).scalar_one()
    )
    statement = (
        select(Post)
        .where(*where_clause)
        .order_by(Post.published_at.desc(), Post.id.desc())
        .offset(offset)
        .limit(size)
    )
    posts = (await db.execute(statement)).scalars().all()

    items: list[dict[str, Any]] = []
    for post in posts:
        snippet_source = post.summary or post.content or ""
        items.append(
            {
                "id": post.id,
                "title": _highlight(post.title, keyword),
                "snippet": _highlight(_snippet(snippet_source, keyword), keyword),
                "slug": post.slug,
                # 降级模式下不装配标签与分类：要走额外的关联查询，
                # 而这一档的价值在于「还能搜到」，不在于卡片信息完整。
                "tags": [],
                "category_name": "",
                "published_at": to_iso8601(post.published_at),
                "exam_id": None,
                "exam_title": None,
                "order_no": None,
                "type": None,
                "type_label": None,
                "stem": None,
                "score": None,
                "created_at": to_iso8601(post.created_at),
                "mood": None,
            }
        )

    return [
        {
            "type": "post",
            "label": "博客文章",
            "total": total,
            "items": items,
        }
    ]
