"""考试模块业务逻辑。

P6a 覆盖：考试 CRUD、题目导入（JSON/Excel）、刷题模式闭环。
判分状态机的完整实现见 :mod:`app.modules.exam.grading`；
考试模式（名单、时限、提交与人工评判、监控）属 P6b。
"""

from __future__ import annotations

import secrets
from typing import Any

from pydantic import ValidationError
from sqlalchemy.ext.asyncio import AsyncSession

from app.core.errors import BizError, ErrorCode
from app.core.pagination import PageParams, paginate
from app.core.utils import utc_now_naive
from app.modules.exam import repository as repo
from app.modules.exam.grading import judge_answer
from app.modules.exam.importers import parse_questions
from app.modules.exam.models import Exam, ExamStatus
from app.modules.exam.schemas import (
    ExamCreate,
    ExamUpdate,
    JudgeRequest,
    QuestionImportRequest,
    QuestionIn,
    exam_payload,
    question_payload,
    take_info_payload,
)

#: token 字符集：去掉易混淆的 0/o/1/l
_TOKEN_ALPHABET = "abcdefghijkmnpqrstuvwxyz23456789"
_TOKEN_LENGTH = 6
_TOKEN_MAX_ATTEMPTS = 20


def _generate_token() -> str:
    return "".join(secrets.choice(_TOKEN_ALPHABET) for _ in range(_TOKEN_LENGTH))


async def _unique_token(db: AsyncSession, requested: str | None) -> str:
    if requested:
        if await repo.token_exists(db, requested):
            raise BizError(ErrorCode.EXAM_TOKEN_CONFLICT)
        return requested
    for _ in range(_TOKEN_MAX_ATTEMPTS):
        candidate = _generate_token()
        if not await repo.token_exists(db, candidate):
            return candidate
    raise BizError(ErrorCode.INTERNAL_ERROR, "无法生成唯一 token，请稍后重试")


async def _require_exam(db: AsyncSession, exam_id: int) -> Exam:
    exam = await repo.get_exam(db, exam_id)
    if exam is None or exam.deleted_at is not None:
        raise BizError(ErrorCode.EXAM_NOT_FOUND)
    return exam


def _ensure_not_running(exam: Exam, action: str) -> None:
    """规划书 11.9：进行中的考试禁止归档与删除。"""
    if int(exam.status) == int(ExamStatus.RUNNING):
        raise BizError(ErrorCode.EXAM_STATE_CONFLICT, f"进行中的考试不能{action}，请先结束")


# ---------------- 考试 CRUD ----------------


async def list_exams(
    db: AsyncSession,
    params: PageParams,
    *,
    group: str = repo.GROUP_DEFAULT,
) -> tuple[list[dict[str, Any]], int]:
    stmt = repo.build_exam_query(group=group, keyword=params.keyword)
    field, order = params.resolve_sort(repo.EXAM_SORT_FIELDS, repo.DEFAULT_EXAM_SORT)
    column = repo.EXAM_SORT_FIELDS[field]
    primary = column.desc if order == "desc" else column.asc
    tiebreaker = Exam.id.desc if order == "desc" else Exam.id.asc
    stmt = stmt.order_by(primary(), tiebreaker())

    rows, total = await paginate(db, stmt, params)
    counts = await repo.count_questions_by_exam(db, [row.id for row in rows])
    return [exam_payload(row, question_count=counts.get(row.id, 0)) for row in rows], total


async def get_exam(db: AsyncSession, exam_id: int) -> dict[str, Any]:
    exam = await _require_exam(db, exam_id)
    return exam_payload(exam, question_count=await repo.count_questions(db, exam_id))


async def create_exam(db: AsyncSession, payload: ExamCreate) -> dict[str, Any]:
    token = await _unique_token(db, payload.token)
    exam = repo.build_exam(
        title=payload.title.strip(),
        token=token,
        mode=payload.mode,
        status=payload.status,
        duration_min=payload.duration_min,
        start_at=payload.start_at,
        end_at=payload.end_at,
        pass_score=payload.pass_score,
    )
    await repo.add_exam(db, exam)
    await db.commit()
    await db.refresh(exam)
    return exam_payload(exam, question_count=0)


async def update_exam(db: AsyncSession, exam_id: int, payload: ExamUpdate) -> dict[str, Any]:
    exam = await _require_exam(db, exam_id)

    values = payload.model_dump(exclude_unset=True)
    if not values:
        raise BizError(ErrorCode.PARAM_INVALID, "没有需要更新的字段")
    if "title" in values:
        if values["title"] is None:
            raise BizError(ErrorCode.PARAM_INVALID, "title 不能为 null")
        values["title"] = values["title"].strip()

    for field, value in values.items():
        setattr(exam, field, value)

    await db.commit()
    await db.refresh(exam)
    return exam_payload(exam, question_count=await repo.count_questions(db, exam_id))


async def set_archived(db: AsyncSession, exam_id: int, archived: bool) -> dict[str, Any]:
    exam = await _require_exam(db, exam_id)
    if archived:
        _ensure_not_running(exam, "归档")
    exam.archived = archived
    exam.archived_at = utc_now_naive() if archived else None
    await db.commit()
    await db.refresh(exam)
    return exam_payload(exam, question_count=await repo.count_questions(db, exam_id))


async def soft_delete_exam(db: AsyncSession, exam_id: int) -> None:
    exam = await _require_exam(db, exam_id)
    _ensure_not_running(exam, "删除")
    exam.deleted_at = utc_now_naive()
    await db.commit()


async def restore_exam(db: AsyncSession, exam_id: int) -> dict[str, Any]:
    """从回收站还原。"""
    exam = await repo.get_exam(db, exam_id)
    if exam is None or exam.deleted_at is None:
        raise BizError(ErrorCode.EXAM_NOT_FOUND)
    exam.deleted_at = None
    await db.commit()
    await db.refresh(exam)
    return exam_payload(exam, question_count=await repo.count_questions(db, exam_id))


# ---------------- 题目导入与管理 ----------------


def _validation_message(exc: ValidationError) -> str:
    first = exc.errors()[0]
    location = ".".join(str(part) for part in first.get("loc", ()) if part != "__root__")
    message = str(first.get("msg", "取值不合法"))
    return f"{location}：{message}" if location else message


async def import_questions(
    db: AsyncSession, exam_id: int, payload: QuestionImportRequest
) -> dict[str, Any]:
    """以 JSON 请求体导入题目。"""
    await _require_exam(db, exam_id)

    if payload.replace:
        await repo.clear_questions(db, exam_id)

    existing = await repo.count_questions(db, exam_id)
    rows = []
    for index, question in enumerate(payload.questions, start=1):
        rows.append(
            repo.build_question(
                exam_id=exam_id,
                order_no=question.order_no or existing + index,
                type_=question.type,
                stem=question.stem,
                options=[option.model_dump() for option in question.options],
                answer=question.answer,
                analysis=question.analysis,
                knowledge_tags=question.knowledge_tags,
                score=question.score,
            )
        )
    await repo.add_questions(db, rows)
    await db.commit()
    total = await repo.count_questions(db, exam_id)
    return {"imported": len(rows), "total": total}


async def import_questions_from_file(
    db: AsyncSession,
    exam_id: int,
    *,
    filename: str | None,
    data: bytes,
    replace: bool = False,
) -> dict[str, Any]:
    """从上传的 JSON / Excel 文件导入题目。

    逐行校验并在首个错误处中止，事务未提交因此不会留下半截数据。
    """
    raw_items = parse_questions(filename, data)
    if not raw_items:
        raise BizError(ErrorCode.EXAM_IMPORT_INVALID, "文件里没有可导入的题目")

    validated: list[QuestionIn] = []
    for index, item in enumerate(raw_items, start=1):
        row_number = item.get("_row")
        label = f"第 {row_number} 行" if row_number else f"第 {index} 项"
        cleaned = {key: value for key, value in item.items() if not key.startswith("_")}
        try:
            validated.append(QuestionIn(**cleaned))
        except ValidationError as exc:
            raise BizError(
                ErrorCode.EXAM_IMPORT_INVALID,
                f"{label} 校验失败：{_validation_message(exc)}",
            ) from exc

    return await import_questions(
        db, exam_id, QuestionImportRequest(questions=validated, replace=replace)
    )


async def list_exam_questions(db: AsyncSession, exam_id: int) -> list[dict[str, Any]]:
    """后台查看题目（**含答案与解析**）。"""
    await _require_exam(db, exam_id)
    questions = await repo.list_questions(db, exam_id)
    return [question_payload(item, include_answer=True) for item in questions]


async def delete_exam_question(db: AsyncSession, exam_id: int, question_id: int) -> None:
    await _require_exam(db, exam_id)
    question = await repo.get_question(db, question_id)
    if question is None or question.exam_id != exam_id:
        raise BizError(ErrorCode.EXAM_NOT_FOUND, "题目不存在")
    await db.delete(question)
    await db.commit()


# ---------------- 刷题（公开，凭 token） ----------------


async def _require_open_exam(db: AsyncSession, token: str) -> Exam:
    """校验 token 与开放状态。"""
    exam = await repo.get_exam_by_token(db, token)
    if exam is None or exam.deleted_at is not None:
        raise BizError(ErrorCode.EXAM_NOT_FOUND)

    status = int(exam.status)
    if status == int(ExamStatus.UNPUBLISHED):
        raise BizError(ErrorCode.EXAM_NOT_STARTED, "该考试尚未开放")
    if status == int(ExamStatus.FINISHED):
        raise BizError(ErrorCode.EXAM_NOT_FOUND)

    now = utc_now_naive()
    if exam.start_at is not None and now < exam.start_at:
        raise BizError(ErrorCode.EXAM_NOT_STARTED, "考试尚未开始")
    if exam.end_at is not None and now >= exam.end_at:
        raise BizError(ErrorCode.EXAM_NOT_FOUND)
    return exam


async def get_take_info(db: AsyncSession, token: str) -> dict[str, Any]:
    """考生入口信息。"""
    exam = await _require_open_exam(db, token)
    count = await repo.count_questions(db, exam.id)
    payload = take_info_payload(exam, question_count=count)
    questions = await repo.list_questions(db, exam.id)
    payload["total_score"] = float(sum((item.score or 0) for item in questions))
    return payload


async def list_take_questions(db: AsyncSession, token: str) -> list[dict[str, Any]]:
    """取题目列表（**不含答案与解析**）。"""
    exam = await _require_open_exam(db, token)
    questions = await repo.list_questions(db, exam.id)
    return [question_payload(item, include_answer=False) for item in questions]


async def judge_question(db: AsyncSession, token: str, payload: JudgeRequest) -> dict[str, Any]:
    """刷题模式：判定单题并返回标准答案与解析（规划书 11.1）。"""
    exam = await _require_open_exam(db, token)
    question = await repo.get_question(db, payload.question_id)
    if question is None or question.exam_id != exam.id:
        raise BizError(ErrorCode.EXAM_NOT_FOUND, "题目不存在")

    result = judge_answer(
        question_type=int(question.type),
        reference_answer=question.answer,
        analysis=question.analysis,
        score=question.score,
        user_answer=payload.user_answer,
    )
    return {
        "question_id": question.id,
        "type": int(question.type),
        "auto_scored": result.auto_scored,
        "correct": result.correct,
        "score": float(result.score),
        "needs_manual_review": result.needs_manual_review,
        "answer": result.answer,
        "analysis": result.analysis,
    }
