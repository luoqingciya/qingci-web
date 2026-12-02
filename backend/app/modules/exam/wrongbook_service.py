"""错题本与艾宾浩斯复习（仅刷题模式记录）。

复习间隔（天）：**1 / 2 / 4 / 7 / 15**——经典艾宾浩斯节点的简化版：

- 刷题判题答错 → 进本（已有条目则打回第 0 阶段），next = 明天；
- 复习答对 → 阶段 +1，间隔随之拉长；走完 5 个阶段判「已掌握」（next 置空）；
- 复习答错 → 打回第 0 阶段，``wrong_count`` +1。

复习判卷由**服务端**完成（客观题走与刷题同一 judge 管线；主观题无法自动
判卷，由学习者对照解析自评），复习作答提交后才下发答案与解析——与刷题
「答案不下发」的原则一致。

归属是 ``learner_key``：浏览器本地随机 UUID，作为设备身份而非人的身份。
"""

from __future__ import annotations

import json
from datetime import timedelta
from typing import Any

from sqlalchemy.exc import IntegrityError
from sqlalchemy.ext.asyncio import AsyncSession

from app.core.errors import BizError, ErrorCode
from app.core.utils import to_iso8601, utc_now_naive
from app.modules.exam import repository as exam_repo
from app.modules.exam import wrongbook_repository as wrongbook_repo
from app.modules.exam.grading import judge_answer
from app.modules.exam.models import QUESTION_TYPE_LABELS, ExamMode, ExamQuestion, QuestionType
from app.modules.exam.wrongbook_models import WrongQuestion

#: 艾宾浩斯复习间隔（天）。stage=N 表示「下一次复习在 N 天后」对应的表序号
REVIEW_INTERVAL_DAYS = (1, 2, 4, 7, 15)

_LEARNER_KEY_PATTERN = "[A-Za-z0-9-]{8,64}"


def learner_key_pattern() -> str:
    """learner_key 的校验正则（路由 Query 与 pydantic 共用）。"""
    return _LEARNER_KEY_PATTERN


def _payload(row: WrongQuestion, question: ExamQuestion) -> dict[str, Any]:
    options = question.options
    if isinstance(options, str):
        options = json.loads(options)
    return {
        "question_id": question.id,
        "exam_id": question.exam_id,
        "type": int(question.type),
        "type_label": QUESTION_TYPE_LABELS.get(int(question.type), "未知"),
        "stem": question.stem,
        "options": options or [],
        "score": float(question.score or 0),
        "wrong_count": row.wrong_count,
        "stage": row.stage,
        "next_review_at": to_iso8601(row.next_review_at),
        "last_wrong_at": to_iso8601(row.last_wrong_at),
        # **不含 answer / analysis**：复习作答提交后才随判卷结果返回
    }


async def record_judgement(
    db: AsyncSession, *, question: ExamQuestion, learner_key: str, correct: bool
) -> dict[str, Any]:
    """刷题判题后登记错题状态。

    答对且不在错题本里是 no-op（不算复习，正常刷题不该推动复习队列）。
    """
    now = utc_now_naive()
    row = await wrongbook_repo.get_wrong(db, question.id, learner_key)

    if row is None:
        if correct:
            return {
                "recorded": False,
                "stage": None,
                "wrong_count": 0,
                "next_review_at": None,
                "mastered": False,
            }
        row = WrongQuestion(
            question_id=question.id,
            learner_key=learner_key,
            wrong_count=1,
            stage=0,
            next_review_at=now + timedelta(days=REVIEW_INTERVAL_DAYS[0]),
            last_wrong_at=now,
            last_correct_at=None,
            created_at=now,
            updated_at=now,
        )
        db.add(row)
        try:
            await db.commit()
            return {
                "recorded": True,
                "stage": row.stage,
                "wrong_count": row.wrong_count,
                "next_review_at": to_iso8601(row.next_review_at),
                "mastered": False,
            }
        except IntegrityError:
            # 并发判题同时写入同一 (question_id, learner_key)：回滚后重查走更新分支
            await db.rollback()
            row = await wrongbook_repo.get_wrong(db, question.id, learner_key)
            if row is None:  # pragma: no cover
                raise

    if correct:
        # 复习通过：阶段推进；走完 5 个间隔即「已掌握」
        row.stage = row.stage + 1
        row.last_correct_at = now
        if row.stage >= len(REVIEW_INTERVAL_DAYS):
            row.next_review_at = None
        else:
            row.next_review_at = now + timedelta(days=REVIEW_INTERVAL_DAYS[row.stage])
    else:
        # 又答错：打回第 0 阶段，从明天重来
        row.wrong_count = row.wrong_count + 1
        row.stage = 0
        row.last_wrong_at = now
        row.next_review_at = now + timedelta(days=REVIEW_INTERVAL_DAYS[0])
    row.updated_at = now
    await db.commit()
    return {
        "recorded": True,
        "stage": row.stage,
        "wrong_count": row.wrong_count,
        "next_review_at": to_iso8601(row.next_review_at),
        "mastered": row.next_review_at is None,
    }


async def _require_live_practice_question(db: AsyncSession, question_id: int) -> ExamQuestion:
    """取题目，并确认所属考试仍可用且是刷题模式。

    列表查询已经联表过滤，但 ``reveal`` / ``review`` 是按 question_id 直取的——
    只要错题条目还在，已删考试或已转正式考试的题目仍能读到答案与解析。
    这两处必须走同一个守卫，否则过滤只是遮住了列表。
    """
    question = await exam_repo.get_question(db, question_id)
    if question is None:
        raise BizError(ErrorCode.EXAM_NOT_FOUND, "题目不存在")
    exam = await exam_repo.get_exam(db, question.exam_id)
    if exam is None or exam.deleted_at is not None or int(exam.mode) != int(ExamMode.PRACTICE):
        # 与「题目不存在」同一口径：不向调用方透露这道题原本属于哪场考试
        raise BizError(ErrorCode.EXAM_NOT_FOUND, "题目不存在")
    return question


async def list_wrongbook(db: AsyncSession, learner_key: str) -> dict[str, Any]:
    """错题本全量（按学习者聚合跨考试），分三组：待复习 / 稍后 / 已掌握。"""
    rows = await wrongbook_repo.list_with_questions(db, learner_key)
    now = utc_now_naive()
    due: list[dict[str, Any]] = []
    upcoming: list[dict[str, Any]] = []
    mastered: list[dict[str, Any]] = []
    for row, question, exam_title in rows:
        item = _payload(row, question)
        item["exam_title"] = exam_title
        if row.next_review_at is None:
            mastered.append(item)
        elif row.next_review_at <= now:
            due.append(item)
        else:
            upcoming.append(item)
    return {
        "counts": {"due": len(due), "upcoming": len(upcoming), "mastered": len(mastered)},
        "due": due,
        "upcoming": upcoming,
        "mastered": mastered,
    }


async def review(
    db: AsyncSession,
    learner_key: str,
    question_id: int,
    user_answer: str | None,
    passed: bool | None,
) -> dict[str, Any]:
    """复习作答：服务端判卷（客观题）或采信自评（主观题），推进 / 重置阶段。"""
    question = await _require_live_practice_question(db, question_id)
    row = await wrongbook_repo.get_wrong(db, question.id, learner_key)
    if row is None:
        raise BizError(ErrorCode.EXAM_NOT_FOUND, "该题不在你的错题本里")

    result = judge_answer(
        question_type=int(question.type),
        reference_answer=question.answer,
        analysis=question.analysis,
        score=question.score,
        user_answer=user_answer,
    )
    is_objective = int(question.type) in (
        int(QuestionType.SINGLE),
        int(QuestionType.MULTIPLE),
        int(QuestionType.JUDGE),
    )
    if is_objective:
        correct = bool(result.correct)
    elif passed is None:
        # 填空 / 代码 / 简答无法自动判卷：由学习者对照解析自评
        raise BizError(
            ErrorCode.PARAM_INVALID,
            "该题型无法自动判卷，请对照解析后标记是否答对",
        )
    else:
        correct = passed

    state = await record_judgement(db, question=question, learner_key=learner_key, correct=correct)
    state.update(
        {
            "question_id": question.id,
            "correct": correct,
            "needs_manual_review": bool(result.needs_manual_review),
            "answer": result.answer,
            "analysis": result.analysis,
        }
    )
    return state


async def reveal(db: AsyncSession, learner_key: str, question_id: int) -> dict[str, Any]:
    """查看错题的标准答案与解析（**只读**，不推进复习阶段）。

    主观题（填空 / 简答 / 代码）无法自动判卷，必须先看到解析再自评。
    没有这个接口时，前端只能先「假装提交一次作答」才能拿到解析——而主观题
    界面上根本没有提交按钮，整类题型在错题本里卡死。
    """
    question = await _require_live_practice_question(db, question_id)
    row = await wrongbook_repo.get_wrong(db, question.id, learner_key)
    if row is None:
        raise BizError(ErrorCode.EXAM_NOT_FOUND, "该题不在你的错题本里")
    return {
        "question_id": question.id,
        "type": int(question.type),
        "answer": question.answer,
        "analysis": question.analysis,
    }


async def remove(db: AsyncSession, learner_key: str, question_id: int) -> None:
    deleted = await wrongbook_repo.delete_wrong(db, question_id, learner_key)
    if not deleted:
        raise BizError(ErrorCode.EXAM_NOT_FOUND, "该题不在你的错题本里")
