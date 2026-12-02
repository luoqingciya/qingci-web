"""考试模块业务逻辑。

P6a 覆盖：考试 CRUD、题目导入（JSON/Excel）、刷题模式闭环。
判分状态机的完整实现见 :mod:`app.modules.exam.grading`；
考试模式（名单、时限、提交与人工评判、监控）属 P6b。
"""

from __future__ import annotations

import asyncio
import secrets
import shutil
from decimal import Decimal
from typing import Any

from pydantic import ValidationError
from sqlalchemy.ext.asyncio import AsyncSession

from app.core.config import settings
from app.core.crud import apply_patch, extract_patch
from app.core.errors import BizError, ErrorCode
from app.core.pagination import PageParams, paginate
from app.core.utils import utc_now_naive
from app.modules.exam import proctor_repository as proctor_repo
from app.modules.exam import repository as repo
from app.modules.exam import submission_repository as sub_repo
from app.modules.exam import wrongbook_service
from app.modules.exam.grading import judge_answer
from app.modules.exam.importers import parse_questions
from app.modules.exam.models import Exam, ExamMode, ExamStatus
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
from app.modules.exam.stats_service import invalidate_exam_stats

#: token 字符集：去掉易混淆的 0/o/1/l
_TOKEN_ALPHABET = "abcdefghijkmnpqrstuvwxyz23456789"
#: 20 位：31^20 ≈ 10^30，考生链接不可枚举（此前 6 位偏短，已统一加长）
_TOKEN_LENGTH = 20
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


async def regenerate_token(db: AsyncSession, exam_id: int) -> dict[str, Any]:
    """重新生成考生入口 token（长 token 政策后存量考试换链、链接泄漏轮换用）。

    旧 token **立即失效**——已分发到考生手里的链接会作废，调用方（前端）
    必须先经确认框。
    """
    exam = await _require_exam(db, exam_id)
    exam.token = await _unique_token(db, None)
    await db.commit()
    await db.refresh(exam)
    return {"token": exam.token}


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

    values = extract_patch(payload, not_null_fields=("title", "mode", "status"))
    if "title" in values:
        values["title"] = values["title"].strip()

    apply_patch(exam, values, touch_updated_at=False)

    await db.commit()
    await db.refresh(exam)
    # pass_score / title / status 都会进统计返回体，改了就得重算
    invalidate_exam_stats(exam_id)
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


async def soft_delete_exam(
    db: AsyncSession, exam_id: int, *, confirm: bool = False
) -> dict[str, Any]:
    """移入回收站（软删除，可还原）。

    有待评判的答卷时必须二次确认（规划书 11.9）：删掉之后评判入口就没了，
    老师得先还原才能继续评。这里不直接拒绝，只要求显式确认——
    刚考完还没评卷是常态，不让删反而会逼人去改数据库。
    """
    exam = await _require_exam(db, exam_id)
    _ensure_not_running(exam, "删除")

    pending = len(await sub_repo.list_pending_review_submissions(db, exam_id))
    if pending and not confirm:
        raise BizError(
            ErrorCode.EXAM_DELETE_NEEDS_CONFIRM,
            f"有 {pending} 份答卷待评判，删除后需从回收站还原才能继续评判",
            detail={"pending_reviews": pending},
        )

    exam.deleted_at = utc_now_naive()
    await db.commit()
    invalidate_exam_stats(exam_id)
    return {"deleted": True, "pending_reviews": pending}


def _remove_proctor_dir(exam_id: int) -> int:
    """删除该考试的抓拍目录，返回删掉的文件数。

    刻意做成**同步函数**：一是指纹清晰、可直接单测；二是由调用方决定是否丢进线程，
    避免在 async 函数体里直接写阻塞的文件操作（ruff ASYNC240 也会拦）。
    """
    root = settings.upload_path.resolve()
    directory = (root / "proctor" / str(exam_id)).resolve()
    # 路径由整数拼接而来，理论上不会越界，仍校验一次
    if not directory.is_relative_to(root) or not directory.exists():
        return 0

    removed = sum(1 for path in directory.rglob("*") if path.is_file())
    shutil.rmtree(directory, ignore_errors=True)
    return removed


async def purge_preview(db: AsyncSession, exam_id: int) -> dict[str, Any]:
    """彻底删除前的「将删除什么」预览（规划书 11.9）。

    不可逆操作必须让用户看到代价：只说「确定要删除吗」，没人知道会丢多少东西。
    """
    exam = await repo.get_exam(db, exam_id)
    if exam is None:
        raise BizError(ErrorCode.EXAM_NOT_FOUND)
    if exam.deleted_at is None:
        raise BizError(ErrorCode.EXAM_STATE_CONFLICT, "请先移入回收站，再执行彻底删除")

    answers = await sub_repo.list_answers_by_exam(db, exam_id)
    events = await proctor_repo.count_events_grouped(db, exam_id)
    # 预览只报数量，用 count 而不是把抓拍整行拉回来
    snapshot_count = await proctor_repo.count_snapshots_by_exam(db, exam_id)
    root = settings.upload_path.resolve()
    directory = (root / "proctor" / str(exam_id)).resolve()
    files = (
        sum(1 for path in directory.rglob("*") if path.is_file())
        if directory.is_relative_to(root) and directory.exists()
        else 0
    )

    return {
        "title": exam.title,
        "participants": len(await sub_repo.list_participants(db, exam_id)),
        "submissions": len(await sub_repo.list_submissions(db, exam_id)),
        "answers": sum(len(items) for items in answers.values()),
        "questions": await repo.count_questions(db, exam_id),
        "proctor_events": sum(events.values()),
        "proctor_snapshots": snapshot_count,
        "snapshot_files": files,
    }


async def purge_exam(db: AsyncSession, exam_id: int, *, title: str) -> dict[str, Any]:
    """彻底删除：物理删除全部关联数据与磁盘抓拍文件（规划书 11.9，不可逆）。

    两道闸门：

    1. **必须先在回收站里**。否则「彻底删除」就成了随手可点的按钮，
       误操作的代价是整场考试的数据消失。
    2. **必须逐字输入考试标题**。标题是用户唯一确定「删对了」的依据。
    """
    exam = await repo.get_exam(db, exam_id)
    if exam is None:
        raise BizError(ErrorCode.EXAM_NOT_FOUND)
    if exam.deleted_at is None:
        raise BizError(ErrorCode.EXAM_STATE_CONFLICT, "请先移入回收站，再执行彻底删除")
    if title.strip() != exam.title:
        raise BizError(ErrorCode.PARAM_INVALID, "输入的考试标题不一致，已取消彻底删除")
    _ensure_not_running(exam, "彻底删除")

    summary = await purge_preview(db, exam_id)
    # 先清磁盘再删库：库删掉之后 file_path 就再也查不到了，文件会变成孤儿
    removed = await asyncio.to_thread(_remove_proctor_dir, exam_id)

    # 其余关联表由 ON DELETE CASCADE 连带清理（规划书 11.9）
    await db.delete(exam)
    await db.commit()
    invalidate_exam_stats(exam_id)

    return {"purged": True, "removed_files": removed, **summary}


async def restore_exam(db: AsyncSession, exam_id: int) -> dict[str, Any]:
    """从回收站还原。"""
    exam = await repo.get_exam(db, exam_id)
    if exam is None or exam.deleted_at is None:
        raise BizError(ErrorCode.EXAM_NOT_FOUND)
    exam.deleted_at = None
    await db.commit()
    await db.refresh(exam)
    invalidate_exam_stats(exam_id)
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
        if await sub_repo.count_submissions(db, exam_id):
            raise BizError(
                ErrorCode.EXAM_STATE_CONFLICT,
                "该场考试已有答卷记录，不能清空替换题库（会连带删除考生作答）",
            )
        await repo.clear_questions(db, exam_id)

    base_order = await repo.max_question_order_no(db, exam_id)
    rows = []
    for index, question in enumerate(payload.questions, start=1):
        rows.append(
            repo.build_question(
                exam_id=exam_id,
                order_no=question.order_no or base_order + index,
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
    invalidate_exam_stats(exam_id)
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
    # openpyxl 解析整本 xlsx 是同步阻塞的；大文件能吃掉几百毫秒到数秒
    raw_items = await asyncio.to_thread(parse_questions, filename, data)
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

    try:
        batch = QuestionImportRequest(questions=validated, replace=replace)
    except ValidationError as exc:
        raise BizError(
            ErrorCode.EXAM_IMPORT_INVALID,
            f"导入校验失败：{_validation_message(exc)}",
        ) from exc

    return await import_questions(db, exam_id, batch)


async def list_exam_questions(db: AsyncSession, exam_id: int) -> list[dict[str, Any]]:
    """后台查看题目（**含答案与解析**）。"""
    await _require_exam(db, exam_id)
    questions = await repo.list_questions(db, exam_id)
    return [question_payload(item, include_answer=True) for item in questions]


async def create_exam_question(
    db: AsyncSession, exam_id: int, payload: QuestionIn
) -> dict[str, Any]:
    """后台在线新增单题。

    以前只能整份 Excel 重传，改一道错字要重导整卷（还会丢掉原有的题目顺序）。
    """
    await _require_exam(db, exam_id)
    base_order = await repo.max_question_order_no(db, exam_id)
    row = repo.build_question(
        exam_id=exam_id,
        order_no=payload.order_no or base_order + 1,
        type_=payload.type,
        stem=payload.stem,
        options=[option.model_dump() for option in payload.options],
        answer=payload.answer,
        analysis=payload.analysis,
        knowledge_tags=payload.knowledge_tags,
        score=payload.score,
    )
    await repo.add_questions(db, [row])
    await db.commit()
    await db.refresh(row)
    invalidate_exam_stats(exam_id)
    return question_payload(row, include_answer=True)


async def update_exam_question(
    db: AsyncSession, exam_id: int, question_id: int, payload: QuestionIn
) -> dict[str, Any]:
    """后台编辑单题（错字修正、解析补全、选项调整）。

    **已有答卷时禁止改答案与分值**：已判分的答卷不会重算，改了之后
    「历史得分」与「当前标准答案 / 满分」就对不上，成绩单会自相矛盾。
    题干与解析随时可改——那不影响判分。
    """
    await _require_exam(db, exam_id)
    question = await repo.get_question(db, question_id)
    if question is None or question.exam_id != exam_id:
        raise BizError(ErrorCode.EXAM_NOT_FOUND, "题目不存在")

    grading_changed = (
        int(question.type) != int(payload.type)
        or (question.answer or "").strip() != (payload.answer or "").strip()
        or Decimal(question.score or 0) != Decimal(payload.score)
    )
    if grading_changed and await sub_repo.count_submissions(db, exam_id):
        raise BizError(
            ErrorCode.EXAM_STATE_CONFLICT,
            "该场考试已有答卷，不能再修改题型、答案或分值（题干与解析可以改）",
        )

    question.type = payload.type
    question.stem = payload.stem
    question.options = [option.model_dump() for option in payload.options]
    question.answer = payload.answer.strip() if payload.answer else None
    question.analysis = payload.analysis
    question.knowledge_tags = payload.knowledge_tags
    question.score = payload.score
    if payload.order_no is not None:
        question.order_no = payload.order_no
    await db.commit()
    await db.refresh(question)
    invalidate_exam_stats(exam_id)
    return question_payload(question, include_answer=True)


async def delete_exam_question(db: AsyncSession, exam_id: int, question_id: int) -> None:
    await _require_exam(db, exam_id)
    question = await repo.get_question(db, question_id)
    if question is None or question.exam_id != exam_id:
        raise BizError(ErrorCode.EXAM_NOT_FOUND, "题目不存在")
    if await sub_repo.count_submissions(db, exam_id):
        raise BizError(
            ErrorCode.EXAM_STATE_CONFLICT,
            "该场考试已有答卷，不能删除题目（会连带删除考生该题作答记录）",
        )
    await db.delete(question)
    await db.commit()
    invalidate_exam_stats(exam_id)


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
    """考生入口信息。

    与 :func:`_require_open_exam` 的区别在于**已结束的考试不报错**：考试结束后
    链接仍是考生唯一的查分入口，直接返回 33001 会让整个 ExamPanel 消失，
    考完就再也查不到成绩。
    """
    exam = await repo.get_exam_by_token(db, token)
    if exam is None or exam.deleted_at is not None:
        raise BizError(ErrorCode.EXAM_NOT_FOUND)

    status = int(exam.status)
    if status == int(ExamStatus.UNPUBLISHED):
        raise BizError(ErrorCode.EXAM_NOT_STARTED, "该考试尚未开放")

    now = utc_now_naive()
    if exam.start_at is not None and now < exam.start_at:
        raise BizError(ErrorCode.EXAM_NOT_STARTED, "考试尚未开始")

    ended = status == int(ExamStatus.FINISHED) or (exam.end_at is not None and now >= exam.end_at)
    count = await repo.count_questions(db, exam.id)
    payload = take_info_payload(exam, question_count=count, ended=ended)
    questions = await repo.list_questions(db, exam.id)
    payload["total_score"] = float(sum((item.score or 0) for item in questions))
    return payload


def _require_practice_mode(exam: Exam) -> None:
    """公开取题 / 判题接口仅对刷题模式开放。

    考试模式的题目与答案只能经 ``/take/{token}/start|save|submit`` 在监考与
    计时约束下取得；否则持有正式考试链接者无需开考即可拉全量题干，并逐题
    调用 ``/check`` 套取标准答案与解析。
    """
    if int(exam.mode) != int(ExamMode.PRACTICE):
        raise BizError(ErrorCode.EXAM_STATE_CONFLICT, "仅刷题模式支持该操作")


async def list_take_questions(db: AsyncSession, token: str) -> list[dict[str, Any]]:
    """取题目列表（**不含答案与解析**，仅刷题模式）。"""
    exam = await _require_open_exam(db, token)
    _require_practice_mode(exam)
    questions = await repo.list_questions(db, exam.id)
    return [question_payload(item, include_answer=False) for item in questions]


async def judge_question(db: AsyncSession, token: str, payload: JudgeRequest) -> dict[str, Any]:
    """刷题模式：判定单题并返回标准答案与解析（规划书 11.1）。"""
    exam = await _require_open_exam(db, token)
    _require_practice_mode(exam)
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
    # 刷题错题本（规划书十八章）：带 learner_key 的判题会登记/推进错题状态；
    # 需人工判卷的题型（correct 为 null）不算「错」，不收进错题本
    wrongbook_state = None
    if payload.learner_key and result.auto_scored:
        wrongbook_state = await wrongbook_service.record_judgement(
            db, question=question, learner_key=payload.learner_key, correct=bool(result.correct)
        )
    out: dict[str, Any] = {
        "question_id": question.id,
        "type": int(question.type),
        "auto_scored": result.auto_scored,
        "correct": result.correct,
        "score": float(result.score),
        "needs_manual_review": result.needs_manual_review,
        "answer": result.answer,
        "analysis": result.analysis,
    }
    if wrongbook_state is not None:
        out["wrongbook"] = wrongbook_state
    return out
