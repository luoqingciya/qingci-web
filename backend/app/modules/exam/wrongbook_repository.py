"""错题本数据访问。"""

from __future__ import annotations

from sqlalchemy import delete, select
from sqlalchemy.ext.asyncio import AsyncSession

from app.modules.exam.models import Exam, ExamQuestion
from app.modules.exam.wrongbook_models import WrongQuestion


async def get_wrong(db: AsyncSession, question_id: int, learner_key: str) -> WrongQuestion | None:
    result = await db.execute(
        select(WrongQuestion).where(
            WrongQuestion.question_id == question_id,
            WrongQuestion.learner_key == learner_key,
        )
    )
    return result.scalars().first()


async def list_with_questions(
    db: AsyncSession, learner_key: str
) -> list[tuple[WrongQuestion, ExamQuestion, str]]:
    """一个学习者的全部错题（含题目数据与所属考试名），最近答错的在前。"""
    stmt = (
        select(WrongQuestion, ExamQuestion, Exam.title)
        .join(ExamQuestion, ExamQuestion.id == WrongQuestion.question_id)
        .join(Exam, Exam.id == ExamQuestion.exam_id)
        .where(WrongQuestion.learner_key == learner_key)
        .order_by(WrongQuestion.last_wrong_at.desc())
    )
    return [
        (row, question, exam_title)
        for row, question, exam_title in (await db.execute(stmt)).all()
    ]


async def delete_wrong(db: AsyncSession, question_id: int, learner_key: str) -> bool:
    result = await db.execute(
        delete(WrongQuestion).where(
            WrongQuestion.question_id == question_id,
            WrongQuestion.learner_key == learner_key,
        )
    )
    await db.commit()
    return bool(result.rowcount)

