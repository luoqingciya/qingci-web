"""考试模式数据访问层：名单、答卷、作答。"""

from __future__ import annotations

from collections.abc import Sequence
from typing import Any

from sqlalchemy import delete, func, select, update
from sqlalchemy.dialects.mysql import insert as mysql_insert
from sqlalchemy.ext.asyncio import AsyncSession

from app.core.database import affected_rows
from app.core.pagination import PageParams, paginate
from app.core.utils import utc_now_naive
from app.modules.exam.models import Exam, ExamQuestion
from app.modules.exam.submission_models import (
    ExamAnswer,
    ExamParticipant,
    ExamSubmission,
    SubmissionStatus,
)

# ---------------- 名单 ----------------


async def get_participant(db: AsyncSession, participant_id: int) -> ExamParticipant | None:
    result = await db.execute(select(ExamParticipant).where(ExamParticipant.id == participant_id))
    return result.scalar_one_or_none()


async def get_participant_by_student_no(
    db: AsyncSession, exam_id: int, student_no: str
) -> ExamParticipant | None:
    result = await db.execute(
        select(ExamParticipant).where(
            ExamParticipant.exam_id == exam_id,
            ExamParticipant.student_no == student_no,
        )
    )
    return result.scalar_one_or_none()


async def list_participants(db: AsyncSession, exam_id: int) -> list[ExamParticipant]:
    """取该场考试的全部名单。

    ⚠️ 同上：**内部全量版本**（名单校验、统计分母、导出都用它）。
    列表接口请用 `paginate_participants`。
    """
    result = await db.execute(
        select(ExamParticipant)
        .where(ExamParticipant.exam_id == exam_id)
        .order_by(ExamParticipant.student_no)
    )
    return list(result.scalars().all())


async def paginate_participants(
    db: AsyncSession,
    exam_id: int,
    params: PageParams,
) -> tuple[list[ExamParticipant], int]:
    """列表接口用的分页版本，按学号升序（与全量版本一致）。"""
    stmt = (
        select(ExamParticipant)
        .where(ExamParticipant.exam_id == exam_id)
        .order_by(ExamParticipant.student_no)
    )
    return await paginate(db, stmt, params)


async def list_student_nos(db: AsyncSession, exam_id: int) -> set[str]:
    result = await db.execute(
        select(ExamParticipant.student_no).where(ExamParticipant.exam_id == exam_id)
    )
    return {str(row[0]) for row in result.all()}


def build_participant(*, exam_id: int, name: str, student_no: str) -> ExamParticipant:
    return ExamParticipant(
        exam_id=exam_id, name=name, student_no=student_no, created_at=utc_now_naive()
    )


async def add_participants(
    db: AsyncSession, rows: Sequence[ExamParticipant]
) -> list[ExamParticipant]:
    db.add_all(list(rows))
    await db.flush()
    return list(rows)


async def clear_participants(db: AsyncSession, exam_id: int) -> int:
    result = await db.execute(delete(ExamParticipant).where(ExamParticipant.exam_id == exam_id))
    await db.flush()
    return affected_rows(result)


# ---------------- 答卷 ----------------


async def get_submission(db: AsyncSession, submission_id: int) -> ExamSubmission | None:
    result = await db.execute(select(ExamSubmission).where(ExamSubmission.id == submission_id))
    return result.scalar_one_or_none()


async def get_submission_by_participant(
    db: AsyncSession, exam_id: int, participant_id: int
) -> ExamSubmission | None:
    result = await db.execute(
        select(ExamSubmission).where(
            ExamSubmission.exam_id == exam_id,
            ExamSubmission.participant_id == participant_id,
        )
    )
    return result.scalar_one_or_none()


async def count_submissions(db: AsyncSession, exam_id: int) -> int:
    """该场考试的答卷数（判「是否已有成绩依赖」时的轻量判断，不要拉全表）。"""
    stmt = select(func.count()).select_from(ExamSubmission).where(ExamSubmission.exam_id == exam_id)
    return int((await db.execute(stmt)).scalar_one())


async def list_submissions(db: AsyncSession, exam_id: int) -> list[ExamSubmission]:
    """取该场考试的全部答卷。

    ⚠️ **这是给内部计算用的全量版本**（统计、导出、批量结算、监控都要遍历全场）。
    列表接口请用 `paginate_submissions` —— 别把这里改成带 limit 的，那会让统计
    静默漏掉后面几页的数据。
    """
    result = await db.execute(
        select(ExamSubmission).where(ExamSubmission.exam_id == exam_id).order_by(ExamSubmission.id)
    )
    return list(result.scalars().all())


async def paginate_submissions(
    db: AsyncSession,
    exam_id: int,
    params: PageParams,
    *,
    pending_only: bool = False,
) -> tuple[list[ExamSubmission], int]:
    """列表接口用的分页版本。

    固定按 id 升序（与全量版本一致），不接 `sort_by`：答卷列表的列都能在页内
    排序意义不大，而多一处排序白名单就多一处要跟索引对齐的地方。
    """
    stmt = select(ExamSubmission).where(ExamSubmission.exam_id == exam_id)
    if pending_only:
        stmt = stmt.where(ExamSubmission.status == int(SubmissionStatus.PENDING_REVIEW))
    return await paginate(db, stmt.order_by(ExamSubmission.id), params)


async def list_submissions_by_ids(
    db: AsyncSession, submission_ids: Sequence[int]
) -> list[ExamSubmission]:
    if not submission_ids:
        return []
    result = await db.execute(
        select(ExamSubmission).where(ExamSubmission.id.in_(list(submission_ids)))
    )
    return list(result.scalars().all())


def build_submission(*, exam_id: int, participant_id: int) -> ExamSubmission:
    return ExamSubmission(
        exam_id=exam_id,
        participant_id=participant_id,
        started_at=utc_now_naive(),
        submitted_at=None,
        total_score=0,
        status=int(SubmissionStatus.IN_PROGRESS),
    )


async def add_submission(db: AsyncSession, submission: ExamSubmission) -> ExamSubmission:
    db.add(submission)
    await db.flush()
    return submission


async def lock_submission(db: AsyncSession, submission_id: int) -> None:
    """对答卷行加排他行锁（避免 REPEATABLE READ 下计数并发越界）。"""
    await db.execute(
        select(ExamSubmission.id).where(ExamSubmission.id == submission_id).with_for_update()
    )


async def claim_session_nonce(db: AsyncSession, submission_id: int, nonce_hash: str) -> bool:
    """仅当 ``session_nonce`` 尚为空时原子绑定新设备摘要。"""
    result = await db.execute(
        update(ExamSubmission)
        .where(
            ExamSubmission.id == submission_id,
            ExamSubmission.session_nonce.is_(None),
        )
        .values(session_nonce=nonce_hash)
    )
    return affected_rows(result) > 0


async def reset_session_nonce(db: AsyncSession, submission_id: int) -> bool:
    """管理员重置进行中答卷的设备绑定，允许考生换机继续作答。"""
    result = await db.execute(
        update(ExamSubmission)
        .where(
            ExamSubmission.id == submission_id,
            ExamSubmission.status == int(SubmissionStatus.IN_PROGRESS),
        )
        .values(session_nonce=None)
    )
    return affected_rows(result) > 0


async def pending_review_groups(db: AsyncSession) -> list[dict[str, Any]]:
    """按考试汇总待评判答卷，剔除回收站中的考试。"""
    count = func.count()
    result = await db.execute(
        select(Exam.id, Exam.title, count)
        .select_from(ExamSubmission)
        .join(Exam, Exam.id == ExamSubmission.exam_id)
        .where(
            ExamSubmission.status == int(SubmissionStatus.PENDING_REVIEW),
            Exam.deleted_at.is_(None),
        )
        .group_by(Exam.id, Exam.title)
        .order_by(count.desc(), Exam.id.desc())
    )
    return [{"exam_id": id_, "title": title, "count": total} for id_, title, total in result]


async def list_pending_review_submissions(db: AsyncSession, exam_id: int) -> list[ExamSubmission]:
    result = await db.execute(
        select(ExamSubmission)
        .where(
            ExamSubmission.exam_id == exam_id,
            ExamSubmission.status == int(SubmissionStatus.PENDING_REVIEW),
        )
        .order_by(ExamSubmission.id)
    )
    return list(result.scalars().all())


# ---------------- 作答 ----------------


async def list_answers(db: AsyncSession, submission_id: int) -> list[ExamAnswer]:
    result = await db.execute(
        select(ExamAnswer)
        .join(ExamQuestion, ExamQuestion.id == ExamAnswer.question_id)
        .where(ExamAnswer.submission_id == submission_id)
        .order_by(ExamQuestion.order_no, ExamQuestion.id)
    )
    return list(result.scalars().all())


async def list_answers_by_exam(db: AsyncSession, exam_id: int) -> dict[int, list[ExamAnswer]]:
    """一次取回整场考试的作答，按 ``submission_id`` 分组。

    统计需要全场每份答卷的每题得分，逐份查询会变成 N+1；
    班级规模虽小，但一次 JOIN 更省事也更好读。
    """
    result = await db.execute(
        select(ExamAnswer)
        .join(ExamSubmission, ExamSubmission.id == ExamAnswer.submission_id)
        .join(ExamQuestion, ExamQuestion.id == ExamAnswer.question_id)
        .where(ExamSubmission.exam_id == exam_id)
        .order_by(ExamAnswer.submission_id, ExamQuestion.order_no, ExamQuestion.id)
    )
    grouped: dict[int, list[ExamAnswer]] = {}
    for answer in result.scalars().all():
        grouped.setdefault(answer.submission_id, []).append(answer)
    return grouped


async def get_answer(db: AsyncSession, answer_id: int) -> ExamAnswer | None:
    result = await db.execute(select(ExamAnswer).where(ExamAnswer.id == answer_id))
    return result.scalar_one_or_none()


async def get_answer_by_question(
    db: AsyncSession, submission_id: int, question_id: int
) -> ExamAnswer | None:
    result = await db.execute(
        select(ExamAnswer)
        .where(
            ExamAnswer.submission_id == submission_id,
            ExamAnswer.question_id == question_id,
        )
        .with_for_update()
        .execution_options(populate_existing=True)
    )
    return result.scalar_one_or_none()


def build_answer(
    *,
    submission_id: int,
    question_id: int,
    user_answer: str | None,
    time_spent_sec: int | None = None,
) -> ExamAnswer:
    """构造一条作答记录（纯函数，不查库、不入库）。

    判分时会为「未作答的题」补记录：那一批题目的作答状态调用方**已经批量查过**，
    再逐题走 ``upsert_answer`` 等于把同样的查询做第二遍。这里只造对象，
    由调用方 `db.add()` 后统一 flush。
    """
    return ExamAnswer(
        submission_id=submission_id,
        question_id=question_id,
        user_answer=user_answer,
        # 首次保存就要落耗时：若这里漏掉，考生答完不再改动这道题时
        # 耗时永远为空（报告页的「每题耗时」全变成「—」）
        time_spent_sec=time_spent_sec,
        score=0,
        auto_scored=False,
        needs_manual_review=False,
    )


async def upsert_answer(
    db: AsyncSession,
    *,
    submission_id: int,
    question_id: int,
    revision: int,
    user_answer: str | None = None,
    time_spent_sec: int | None = None,
) -> None:
    """写入或更新某题的作答（作答阶段只存答案，判分在提交时进行）。

    走 MySQL 原生 ``ON DUPLICATE KEY UPDATE``，不用「先查后插」：自动保存
    每秒可能来好几次，多标签页或网络重试并发时会撞
    ``uq_exam_answers_submission_question`` 直接 500。
    只更新**实际传了**的字段——传 ``None`` 表示「这一项不改」，
    否则一次只带耗时的保存会把答案冲成 NULL。
    """
    updates: dict[str, Any] = {"revision": revision}
    if user_answer is not None:
        updates["user_answer"] = user_answer
    if time_spent_sec is not None:
        updates["time_spent_sec"] = time_spent_sec

    statement = mysql_insert(ExamAnswer).values(
        revision=revision,
        submission_id=submission_id,
        question_id=question_id,
        user_answer=user_answer,
        time_spent_sec=time_spent_sec,
        score=0,
        auto_scored=False,
        needs_manual_review=False,
    )
    statement = statement.on_duplicate_key_update(**updates)
    await db.execute(statement)


async def count_pending_reviews_for_submission(db: AsyncSession, submission_id: int) -> int:
    """某份答卷里还有多少题待人工评判。"""
    result = await db.execute(
        select(func.count())
        .select_from(ExamAnswer)
        .where(
            ExamAnswer.submission_id == submission_id,
            ExamAnswer.needs_manual_review.is_(True),
        )
    )
    return int(result.scalar_one())


async def count_pending_reviews_by_submission(
    db: AsyncSession, submission_ids: Sequence[int]
) -> dict[int, int]:
    """一次算出多份答卷各自还剩多少题待评判。

    答卷列表原来对每一行调一次 `count_pending_reviews_for_submission`，
    一页 20 行就是 20 次查询；分组聚合后只发一条。
    """
    if not submission_ids:
        return {}
    result = await db.execute(
        select(ExamAnswer.submission_id, func.count())
        .where(
            ExamAnswer.submission_id.in_(list(submission_ids)),
            ExamAnswer.needs_manual_review.is_(True),
        )
        .group_by(ExamAnswer.submission_id)
    )
    return {int(row[0]): int(row[1]) for row in result.all()}


async def list_participants_by_ids(
    db: AsyncSession, participant_ids: Sequence[int]
) -> list[ExamParticipant]:
    """按 id 取名单（列表接口只关心当页那几行，不必拉全场）。"""
    if not participant_ids:
        return []
    result = await db.execute(
        select(ExamParticipant).where(ExamParticipant.id.in_(list(participant_ids)))
    )
    return list(result.scalars().all())


async def list_submissions_by_participant_ids(
    db: AsyncSession, participant_ids: Sequence[int]
) -> list[ExamSubmission]:
    """按考生 id 取答卷（名单页判断「有没有答卷」只关心当页那几个人）。"""
    if not participant_ids:
        return []
    result = await db.execute(
        select(ExamSubmission).where(ExamSubmission.participant_id.in_(list(participant_ids)))
    )
    return list(result.scalars().all())


async def count_answers(db: AsyncSession, submission_id: int) -> int:
    result = await db.execute(
        select(func.count())
        .select_from(ExamAnswer)
        .where(ExamAnswer.submission_id == submission_id)
    )
    return int(result.scalar_one())


def as_dict(participant: ExamParticipant) -> dict[str, Any]:
    return {
        "id": participant.id,
        "name": participant.name,
        "student_no": participant.student_no,
    }
