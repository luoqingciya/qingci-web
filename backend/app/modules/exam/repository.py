"""考试模块数据访问层。"""

from __future__ import annotations

from collections.abc import Sequence
from typing import Any

from sqlalchemy import Select, delete, func, select
from sqlalchemy.ext.asyncio import AsyncSession
from sqlalchemy.orm.attributes import InstrumentedAttribute

from app.core.database import affected_rows
from app.core.utils import utc_now_naive
from app.modules.exam.models import Exam, ExamQuestion

EXAM_SORT_FIELDS: dict[str, InstrumentedAttribute[Any]] = {
    "created_at": Exam.created_at,
    "id": Exam.id,
    "title": Exam.title,
}
DEFAULT_EXAM_SORT = "created_at"

#: 列表分组（规划书 11.9）
GROUP_DEFAULT = "default"
GROUP_ARCHIVED = "archived"
GROUP_TRASH = "trash"


# ---------------- exams ----------------


async def get_exam(db: AsyncSession, exam_id: int) -> Exam | None:
    result = await db.execute(select(Exam).where(Exam.id == exam_id))
    return result.scalar_one_or_none()


async def get_exam_by_token(db: AsyncSession, token: str) -> Exam | None:
    result = await db.execute(select(Exam).where(Exam.token == token))
    return result.scalar_one_or_none()


async def token_exists(db: AsyncSession, token: str) -> bool:
    stmt = select(func.count()).select_from(Exam).where(Exam.token == token)
    return int((await db.execute(stmt)).scalar_one()) > 0


def build_exam_query(*, group: str = GROUP_DEFAULT, keyword: str | None = None) -> Select[Any]:
    """按分组构造考试查询（规划书 11.9）。"""
    stmt = select(Exam)
    if group == GROUP_TRASH:
        stmt = stmt.where(Exam.deleted_at.is_not(None))
    elif group == GROUP_ARCHIVED:
        stmt = stmt.where(Exam.deleted_at.is_(None), Exam.archived.is_(True))
    else:
        stmt = stmt.where(Exam.deleted_at.is_(None), Exam.archived.is_(False))
    if keyword:
        stmt = stmt.where(Exam.title.like(f"%{keyword}%"))
    return stmt


def build_exam(*, title: str, token: str, mode: int, status: int, **extra: Any) -> Exam:
    return Exam(
        title=title,
        token=token,
        mode=mode,
        status=status,
        duration_min=extra.get("duration_min"),
        start_at=extra.get("start_at"),
        end_at=extra.get("end_at"),
        pass_score=extra.get("pass_score"),
        archived=False,
        archived_at=None,
        deleted_at=None,
        created_at=utc_now_naive(),
    )


async def add_exam(db: AsyncSession, exam: Exam) -> Exam:
    db.add(exam)
    await db.flush()
    return exam


# ---------------- exam_questions ----------------


async def list_questions(db: AsyncSession, exam_id: int) -> list[ExamQuestion]:
    stmt = (
        select(ExamQuestion)
        .where(ExamQuestion.exam_id == exam_id)
        .order_by(ExamQuestion.order_no, ExamQuestion.id)
    )
    return list((await db.execute(stmt)).scalars().all())


async def get_question(db: AsyncSession, question_id: int) -> ExamQuestion | None:
    result = await db.execute(select(ExamQuestion).where(ExamQuestion.id == question_id))
    return result.scalar_one_or_none()


async def list_all_questions(db: AsyncSession) -> list[ExamQuestion]:
    """取全部题目（跨考试），供搜索索引全量重建使用。

    **必须联表过滤回收站里的考试**：否则重建一次就会把已删除考试的题目
    重新刷回索引，考生搜索时又能看到它们。
    """
    stmt = (
        select(ExamQuestion)
        .join(Exam, Exam.id == ExamQuestion.exam_id)
        .where(Exam.deleted_at.is_(None))
        .order_by(ExamQuestion.exam_id, ExamQuestion.order_no, ExamQuestion.id)
    )
    return list((await db.execute(stmt)).scalars().all())


async def list_exams(db: AsyncSession) -> list[Exam]:
    """取全部考试（含回收站），供索引里补考试标题。"""
    return list((await db.execute(select(Exam))).scalars().all())


async def count_questions(db: AsyncSession, exam_id: int) -> int:
    stmt = select(func.count()).select_from(ExamQuestion).where(ExamQuestion.exam_id == exam_id)
    return int((await db.execute(stmt)).scalar_one())


async def max_question_order_no(db: AsyncSession, exam_id: int) -> int:
    stmt = select(func.max(ExamQuestion.order_no)).where(ExamQuestion.exam_id == exam_id)
    val = (await db.execute(stmt)).scalar_one_or_none()
    return int(val or 0)


async def count_questions_by_exam(db: AsyncSession, exam_ids: Sequence[int]) -> dict[int, int]:
    """批量统计题目数，避免列表页 N+1。"""
    if not exam_ids:
        return {}
    stmt = (
        select(ExamQuestion.exam_id, func.count())
        .where(ExamQuestion.exam_id.in_(list(exam_ids)))
        .group_by(ExamQuestion.exam_id)
    )
    rows = await db.execute(stmt)
    return {int(exam_id): int(total) for exam_id, total in rows.all()}


async def clear_questions(db: AsyncSession, exam_id: int) -> int:
    result = await db.execute(delete(ExamQuestion).where(ExamQuestion.exam_id == exam_id))
    await db.flush()
    return affected_rows(result)


async def add_questions(db: AsyncSession, questions: Sequence[ExamQuestion]) -> list[ExamQuestion]:
    db.add_all(list(questions))
    await db.flush()
    return list(questions)


def build_question(
    *,
    exam_id: int,
    order_no: int,
    type_: int,
    stem: str,
    options: list[dict[str, str]],
    answer: str | None,
    analysis: str | None,
    knowledge_tags: list[str],
    score: Any,
) -> ExamQuestion:
    return ExamQuestion(
        exam_id=exam_id,
        order_no=order_no,
        type=type_,
        stem=stem,
        options=options,
        answer=answer,
        analysis=analysis,
        knowledge_tags=knowledge_tags,
        score=score,
        created_at=utc_now_naive(),
    )
