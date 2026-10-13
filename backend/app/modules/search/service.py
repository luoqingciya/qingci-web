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

from collections.abc import Sequence
from typing import Any, Literal

from fastapi import BackgroundTasks
from loguru import logger
from sqlalchemy.ext.asyncio import AsyncSession

from app.core.config import settings
from app.core.database import SessionLocal
from app.core.errors import BizError, ErrorCode
from app.modules.blog import repository as blog_repo
from app.modules.blog import service as blog_service
from app.modules.blog.models import PostStatus
from app.modules.exam import repository as exam_repo
from app.modules.search import indexes
from app.modules.search.provider import get_provider, require_provider
from app.modules.share import repository as share_repo

SearchKind = Literal["all", "post", "question", "share"]

#: 单次检索每类最多返回多少条
DEFAULT_LIMIT = 10
MAX_LIMIT = 50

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


async def _query_index(
    index: str, keyword: str, *, limit: int, filter: str | None = None
) -> list[dict[str, Any]]:
    """查一个索引。

    引擎挂了要返回业务错误（``SEARCH_UNAVAILABLE``）而不是 500：
    搜索是锦上添花的功能，它坏了不该让前端看到「服务端错误」这种无从下手的提示。
    """
    provider = require_provider()
    try:
        return await provider.search(index, keyword, limit=limit, filter=filter)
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
) -> dict[str, Any]:
    """聚合搜索（规划书第十二章）。

    ``kind=question`` 时必须给 ``exam_token``：考题在开考前保密，
    不允许跨考试检索（附录 A 的 D37）。
    """
    require_provider()
    keyword = query.strip()
    if not keyword:
        raise BizError(ErrorCode.PARAM_INVALID, "搜索关键词不能为空")
    size = _clamp(limit)

    groups: list[dict[str, Any]] = []

    if kind in ("all", "post"):
        hits = await _query_index(
            indexes.POSTS_INDEX,
            keyword,
            limit=size,
            filter=f"status = {int(PostStatus.PUBLISHED)}",
        )
        groups.append(
            {
                "type": "post",
                "label": "博客文章",
                "total": len(hits),
                "items": [_hit(item) for item in hits],
            }
        )

    if kind in ("all", "question"):
        # type=all 时题目是「附加项」：给了 token 就一并搜，没给就只搜文章。
        # 只有显式 type=question 才强制要求 token——否则默认搜索会直接报错。
        if kind == "question" and not exam_token:
            raise BizError(
                ErrorCode.PARAM_INVALID,
                "检索题目需要提供 exam_token（考试题目仅在对应考试内可搜）",
            )
        if exam_token:
            exam = await _require_open_exam(db, exam_token)
            hits = await _query_index(
                indexes.QUESTIONS_INDEX,
                keyword,
                limit=size,
                filter=f"exam_id = {exam.id}",
            )
            groups.append(
                {
                    "type": "question",
                    "label": f"题目（{exam.title}）",
                    "total": len(hits),
                    "items": [_hit(item) for item in hits],
                }
            )

    if kind in ("all", "share") and settings.SEARCH_INDEX_SHARES:
        hits = await _query_index(indexes.SHARES_INDEX, keyword, limit=size)
        groups.append(
            {
                "type": "share",
                "label": "生活分享",
                "total": len(hits),
                "items": [_hit(item) for item in hits],
            }
        )

    return {
        "query": keyword,
        "kind": kind,
        "total": sum(group["total"] for group in groups),
        "groups": [group for group in groups if group["items"]],
    }


async def _require_open_exam(db: AsyncSession, token: str) -> Any:
    """复用考试模块的入口校验，保证「未开放就搜不到」与考生端口径一致。

    两道校验都要：``require_exam_for_take`` 只查存在与软删除，
    ``ensure_exam_open`` 才查未发布 / 未开始 / 已结束。
    """
    from app.modules.exam import submission_service

    exam = await submission_service.require_exam_for_take(db, token)
    submission_service.ensure_exam_open(exam)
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
