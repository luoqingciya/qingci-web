"""考试模式业务逻辑（规划书 11.3 / 11.4 / 11.9 / 11.12）。

与 ``service.py``（题库与刷题）分开，因为考试模式多出「名单 → 答卷 → 作答 → 提交判分
→ 人工评判 → 成绩」整条链路。

几个关键决策：

- **答卷凭证**：开始考试后下发 HMAC 签名的 ``submission_token``（内含 submission_id 与
  exam_id），后续保存与提交都必须带上它。若只传 submission_id，考生可以枚举数字提交别人的卷子。
- **超时自动提交是惰性的**：没有后台调度器，超时判定发生在下一次交互时
  （保存/提交/查看成绩）。前端也有倒计时到点自动提交，两条路径都覆盖。
- **提交后锁定**：答卷状态一旦不是「进行中」就拒绝继续作答。
"""

from __future__ import annotations

import asyncio
import secrets
from collections.abc import Mapping
from datetime import datetime, timedelta
from decimal import Decimal
from typing import Any

from sqlalchemy import update
from sqlalchemy.dialects.mysql import insert as mysql_insert
from sqlalchemy.ext.asyncio import AsyncSession

from app.core.config import settings
from app.core.database import affected_rows
from app.core.errors import BizError, ErrorCode
from app.core.pagination import PageParams
from app.core.security import (
    derive_subkey,
    generate_token,
    sha256_hex,
    sign_payload,
    verify_payload,
)
from app.core.utils import to_iso8601, utc_now_naive
from app.modules.exam import repository as repo
from app.modules.exam import submission_repository as sub_repo
from app.modules.exam.grading import judge_answer
from app.modules.exam.importers import parse_participants
from app.modules.exam.models import QUESTION_TYPE_LABELS, Exam, ExamMode, ExamStatus
from app.modules.exam.schemas import (
    SaveAnswerRequest,
    ScoreAnswerRequest,
    StartExamRequest,
    SubmitExamRequest,
    question_payload,
)
from app.modules.exam.stats_service import invalidate_exam_stats
from app.modules.exam.submission_models import (
    SUBMISSION_STATUS_LABELS,
    ExamParticipant,
    ExamSubmission,
    SubmissionStatus,
)

#: 答卷凭证的额外有效期（分钟）：覆盖考试时长之外的宽限
_TOKEN_SLACK_MINUTES = 120
_TOKEN_DEFAULT_MINUTES = 12 * 60


def _token_secret() -> str:
    return derive_subkey(settings.SECRET_KEY, "exam-submission")


def _issue_submission_token(exam: Exam, submission: ExamSubmission) -> str:
    minutes = (
        exam.duration_min + _TOKEN_SLACK_MINUTES if exam.duration_min else _TOKEN_DEFAULT_MINUTES
    )
    return sign_payload(
        {
            "sid": submission.id,
            "eid": exam.id,
            "scope": "exam",
            "nonce": submission.session_nonce or "",
        },
        _token_secret(),
        ttl_seconds=minutes * 60,
    )


def _parse_submission_token(token: str, exam: Exam) -> tuple[int, str]:
    payload = verify_payload(token, _token_secret())
    if payload is None or payload.get("scope") != "exam":
        raise BizError(ErrorCode.EXAM_NOT_FOUND, "答卷凭证无效或已过期")
    if int(payload.get("eid", 0)) != exam.id:
        raise BizError(ErrorCode.EXAM_NOT_FOUND, "答卷凭证与考试不匹配")
    nonce = payload.get("nonce")
    return int(payload["sid"]), str(nonce) if nonce is not None else ""


# ---------------- 时限 ----------------


def _deadline(exam: Exam, submission: ExamSubmission) -> datetime | None:
    """答卷截止时刻：取「开始时间 + 时长」与考试结束时间中较早者。"""
    if exam.duration_min is None:
        return exam.end_at
    by_duration = submission.started_at + timedelta(minutes=exam.duration_min)
    if exam.end_at is not None:
        return min(by_duration, exam.end_at)
    return by_duration


def _is_expired(exam: Exam, submission: ExamSubmission, now: datetime) -> bool:
    deadline = _deadline(exam, submission)
    return deadline is not None and now >= deadline


# ---------------- 名单 ----------------


async def import_participants_from_file(
    db: AsyncSession,
    exam_id: int,
    *,
    filename: str | None,
    data: bytes,
    replace: bool = False,
) -> dict[str, Any]:
    """导入考生名单。学号在考试内唯一，重复行会被跳过。"""
    exam = await repo.get_exam(db, exam_id)
    if exam is None or exam.deleted_at is not None:
        raise BizError(ErrorCode.EXAM_NOT_FOUND)

    rows = await asyncio.to_thread(parse_participants, filename, data)
    if not rows:
        raise BizError(ErrorCode.EXAM_IMPORT_INVALID, "文件里没有可导入的考生")

    if replace:
        if await sub_repo.count_submissions(db, exam_id) > 0:
            raise BizError(
                ErrorCode.EXAM_STATE_CONFLICT,
                "该场考试已有答卷记录，不能清空重建名单（会连带删除考生答卷与抓拍）",
            )
        await sub_repo.clear_participants(db, exam_id)

    existing = await sub_repo.list_student_nos(db, exam_id)
    seen: set[str] = set()
    to_add: list[ExamParticipant] = []
    skipped = 0
    for row in rows:
        student_no = row["student_no"]
        if student_no in existing or student_no in seen:
            skipped += 1
            continue
        seen.add(student_no)
        to_add.append(
            sub_repo.build_participant(exam_id=exam_id, name=row["name"], student_no=student_no)
        )

    await sub_repo.add_participants(db, to_add)
    await db.commit()
    # 参考率的分母变了，统计缓存必须失效
    invalidate_exam_stats(exam_id)
    total = len(await sub_repo.list_participants(db, exam_id))
    return {"imported": len(to_add), "skipped": skipped, "total": total}


async def list_participants(
    db: AsyncSession, exam_id: int, params: PageParams
) -> tuple[list[dict[str, Any]], int]:
    """考生名单（分页）。"""
    exam = await repo.get_exam(db, exam_id)
    if exam is None or exam.deleted_at is not None:
        raise BizError(ErrorCode.EXAM_NOT_FOUND)

    participants, total = await sub_repo.paginate_participants(db, exam_id, params)
    if not participants:
        return [], total

    # 只查当页这几个人有没有答卷，不再拉全场名单与答卷
    submissions = {
        item.participant_id: item
        for item in await sub_repo.list_submissions_by_participant_ids(
            db, [item.id for item in participants]
        )
    }
    rows: list[dict[str, Any]] = []
    for participant in participants:
        submission = submissions.get(participant.id)
        rows.append(
            {
                **sub_repo.as_dict(participant),
                "has_submission": submission is not None,
                "submission_status": int(submission.status) if submission else None,
            }
        )
    return rows, total


async def delete_participant(db: AsyncSession, exam_id: int, participant_id: int) -> None:
    participant = await sub_repo.get_participant(db, participant_id)
    if participant is None or participant.exam_id != exam_id:
        raise BizError(ErrorCode.EXAM_PARTICIPANT_NOT_FOUND)
    submission = await sub_repo.get_submission_by_participant(db, exam_id, participant_id)
    if submission is not None:
        raise BizError(ErrorCode.EXAM_STATE_CONFLICT, "该考生已有答卷记录，不能删除名单")
    await db.delete(participant)
    await db.commit()
    invalidate_exam_stats(exam_id)


# ---------------- 考生端 ----------------


async def require_exam_for_take(db: AsyncSession, token: str) -> Exam:
    """考试模式下的入口校验（允许已结束的考试用于查成绩的场景由调用方另行判断）。"""
    exam = await repo.get_exam_by_token(db, token)
    if exam is None or exam.deleted_at is not None:
        raise BizError(ErrorCode.EXAM_NOT_FOUND)
    return exam


def ensure_exam_open(exam: Exam) -> None:
    """校验考试处于可作答状态（未发布 / 未开始 / 已结束都拒绝）。"""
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


def exam_session_cookie_name(exam_id: int) -> str:
    """进行中答卷的设备绑定 Cookie 名（按考试隔离）。"""
    return f"qingci_exam_{exam_id}"


async def start_exam_session(
    db: AsyncSession,
    token: str,
    payload: StartExamRequest,
    *,
    cookies: Mapping[str, str] | None = None,
) -> tuple[dict[str, Any], str, str | None]:
    """校验名单并开始（或继续）作答，返回 ``(响应载荷, Cookie 名, 需写入的 nonce)``。

    同设备重连携带匹配的 HttpOnly Cookie 时幂等恢复作答；无有效 Cookie 尝试进入
    已有进行中答卷将被拒绝，防止仅凭公开链接与同学姓名/学号中途劫持答卷。
    """
    exam = await require_exam_for_take(db, token)
    if int(exam.mode) != int(ExamMode.EXAM):
        raise BizError(ErrorCode.EXAM_STATE_CONFLICT, "该链接是刷题模式，无需名单校验")
    ensure_exam_open(exam)

    participant = await sub_repo.get_participant_by_student_no(db, exam.id, payload.student_no)
    # 学号与姓名都要匹配，避免拿别人的学号进入
    if participant is None or participant.name != payload.name:
        raise BizError(ErrorCode.EXAM_PARTICIPANT_NOT_FOUND)

    cookie_name = exam_session_cookie_name(exam.id)
    session_cookie = cookies.get(cookie_name) if cookies else None
    cookie_to_set: str | None = None

    submission = await sub_repo.get_submission_by_participant(db, exam.id, participant.id)
    if submission is None:
        # 「开始作答」被点两下（网络重试、开两个标签页）时，唯一约束
        # (exam_id, participant_id) 只放过一个。用 ON DUPLICATE KEY UPDATE id = id
        # 防止并发下 async rollback 撞上 MissingGreenlet。
        raw_nonce = generate_token(24)
        nonce_hash = sha256_hex(raw_nonce)
        candidate = sub_repo.build_submission(exam_id=exam.id, participant_id=participant.id)
        await db.execute(
            mysql_insert(ExamSubmission)
            .values(
                exam_id=candidate.exam_id,
                participant_id=candidate.participant_id,
                started_at=candidate.started_at,
                submitted_at=candidate.submitted_at,
                total_score=candidate.total_score,
                status=candidate.status,
                session_nonce=nonce_hash,
            )
            .on_duplicate_key_update(id=ExamSubmission.id)
        )
        await db.commit()
        submission = await sub_repo.get_submission_by_participant(db, exam.id, participant.id)
        if submission is None:  # pragma: no cover - 插入后立刻查不到只可能是数据被删
            raise BizError(ErrorCode.EXAM_NOT_FOUND, "答卷创建失败，请重试")
        if int(submission.status) != int(SubmissionStatus.IN_PROGRESS):
            raise BizError(ErrorCode.EXAM_ALREADY_SUBMITTED, "你的答卷已提交，不能重复作答")
        if submission.session_nonce == nonce_hash:
            cookie_to_set = raw_nonce
        elif submission.session_nonce is None:
            if await sub_repo.claim_session_nonce(db, submission.id, nonce_hash):
                await db.commit()
                submission.session_nonce = nonce_hash
                cookie_to_set = raw_nonce
            else:
                submission = await sub_repo.get_submission(db, submission.id)
                if submission is None or not _nonce_matches(
                    session_cookie, submission.session_nonce
                ):
                    raise BizError(
                        ErrorCode.EXAM_STATE_CONFLICT,
                        "该考生的答卷已在其他设备进行中，如需更换设备请联系监考老师重置会话",
                    )
        elif not _nonce_matches(session_cookie, submission.session_nonce):
            raise BizError(
                ErrorCode.EXAM_STATE_CONFLICT,
                "该考生的答卷已在其他设备进行中，如需更换设备请联系监考老师重置会话",
            )
    elif int(submission.status) != int(SubmissionStatus.IN_PROGRESS):
        raise BizError(ErrorCode.EXAM_ALREADY_SUBMITTED, "你的答卷已提交，不能重复作答")
    elif submission.session_nonce is None:
        # 历史记录或管理员已重置会话：原子绑定当前设备
        raw_nonce = generate_token(24)
        nonce_hash = sha256_hex(raw_nonce)
        if await sub_repo.claim_session_nonce(db, submission.id, nonce_hash):
            await db.commit()
            submission.session_nonce = nonce_hash
            cookie_to_set = raw_nonce
        else:
            submission = await sub_repo.get_submission(db, submission.id)
            if submission is None or not _nonce_matches(session_cookie, submission.session_nonce):
                raise BizError(
                    ErrorCode.EXAM_STATE_CONFLICT,
                    "该考生的答卷已在其他设备进行中，如需更换设备请联系监考老师重置会话",
                )
    elif not _nonce_matches(session_cookie, submission.session_nonce):
        raise BizError(
            ErrorCode.EXAM_STATE_CONFLICT,
            "该考生的答卷已在其他设备进行中，如需更换设备请联系监考老师重置会话",
        )

    if _is_expired(exam, submission, utc_now_naive()):
        await _finalize_submission(db, exam, submission)
        await db.commit()
        raise BizError(ErrorCode.EXAM_ALREADY_SUBMITTED, "已超时，系统已自动提交")

    questions = await repo.list_questions(db, exam.id)
    answer_rows = await sub_repo.list_answers(db, submission.id)
    saved = {item.question_id: item.user_answer for item in answer_rows}
    # 已累计的答题用时。**必须一起回填**：`upsert_answer` 是覆盖写，
    # 刷新后前端若从 0 重新计时，下一次保存就会把之前累计的几十秒覆盖掉，
    # 统计页的「平均用时」随之失真。
    saved_times = {
        item.question_id: int(item.time_spent_sec) for item in answer_rows if item.time_spent_sec
    }
    data = {
        "submission_token": _issue_submission_token(exam, submission),
        "submission_id": submission.id,
        "started_at": to_iso8601(submission.started_at),
        "deadline": to_iso8601(_deadline(exam, submission)),
        # 前端据此计算与本机时钟的偏移：考生设备快 5 分钟时，只用 Date.now()
        # 算倒计时会在进场瞬间得到 0 并被「自动交白卷」。
        "server_now": to_iso8601(utc_now_naive()),
        "duration_min": exam.duration_min,
        "name": participant.name,
        "student_no": participant.student_no,
        "questions": [question_payload(item, include_answer=False) for item in questions],
        # 断线重连时回填已作答内容与已累计用时
        "saved_answers": saved,
        "saved_revisions": {item.question_id: item.revision for item in answer_rows},
        "saved_times": saved_times,
    }
    return data, cookie_name, cookie_to_set


def _nonce_matches(session_cookie: str | None, expected_hash: str | None) -> bool:
    if not session_cookie or not expected_hash:
        return False
    return secrets.compare_digest(sha256_hex(session_cookie), expected_hash)


async def start_exam(
    db: AsyncSession,
    token: str,
    payload: StartExamRequest,
    *,
    cookies: Mapping[str, str] | None = None,
) -> dict[str, Any]:
    """兼容直接调用的开考入口（返回响应载荷）。"""
    data, _cookie_name, _raw_nonce = await start_exam_session(db, token, payload, cookies=cookies)
    return data


async def reset_submission_session(db: AsyncSession, submission_id: int) -> None:
    """管理员重置进行中答卷的设备会话绑定（考生死机换机时使用）。"""
    submission = await sub_repo.get_submission(db, submission_id)
    if submission is None:
        raise BizError(ErrorCode.EXAM_NOT_FOUND, "答卷不存在")
    if int(submission.status) != int(SubmissionStatus.IN_PROGRESS):
        raise BizError(ErrorCode.EXAM_STATE_CONFLICT, "仅进行中的答卷可重置设备会话")
    await sub_repo.reset_session_nonce(db, submission_id)
    await db.commit()


async def load_submission(db: AsyncSession, exam: Exam, submission_token: str) -> ExamSubmission:
    submission_id, token_nonce = _parse_submission_token(submission_token, exam)
    submission = await sub_repo.get_submission(db, submission_id)
    if submission is None or submission.exam_id != exam.id:
        raise BizError(ErrorCode.EXAM_NOT_FOUND, "答卷不存在")
    expected_nonce = submission.session_nonce or ""
    if not secrets.compare_digest(token_nonce, expected_nonce):
        raise BizError(ErrorCode.EXAM_STATE_CONFLICT, "当前答题会话已重置或失效，请重新进入考试")
    return submission


async def ensure_active(db: AsyncSession, exam: Exam, submission: ExamSubmission) -> None:
    """答卷可继续作答；考试已结束或超时则结算并拒绝。

    ``submission.status`` 只说明「这份答卷交没交」，不说明「这场考试还开不开」。
    管理员手动点「结束」后 ``exam.status`` 变为 FINISHED，而持有旧
    ``submission_token`` 的考生原来仍能继续写答卷、继续上报监考事件——
    等于把「结束」当成了摆设。这里补上状态校验，并顺手结算，
    否则这条答卷会永远停在「进行中」，统计页也统计不到。
    """
    if int(submission.status) != int(SubmissionStatus.IN_PROGRESS):
        raise BizError(ErrorCode.EXAM_ALREADY_SUBMITTED, "答卷已提交，不能继续作答")
    if int(exam.status) != int(ExamStatus.RUNNING) or _is_expired(
        exam, submission, utc_now_naive()
    ):
        await _finalize_submission(db, exam, submission)
        await db.commit()
        raise BizError(ErrorCode.EXAM_ALREADY_SUBMITTED, "考试已结束，系统已自动提交")


async def save_answer(db: AsyncSession, token: str, payload: SaveAnswerRequest) -> dict[str, Any]:
    """保存单题作答（不判分）。"""
    exam = await require_exam_for_take(db, token)
    submission = await load_submission(db, exam, payload.submission_token)
    # 先对答卷加行锁并刷新状态，消除并发保存与交卷/超时结算之间的竞态
    await sub_repo.lock_submission(db, submission.id)
    await db.refresh(submission)
    await ensure_active(db, exam, submission)

    question = await repo.get_question(db, payload.question_id)
    if question is None or question.exam_id != exam.id:
        raise BizError(ErrorCode.EXAM_NOT_FOUND, "题目不存在")

    # 使用当前读，避免 MySQL 可重复读事务在等待答卷锁后仍看到旧快照。
    previous = await sub_repo.get_answer_by_question(db, submission.id, question.id)
    revision = payload.revision or 0
    # 旧客户端只能继续写未启用版本号的答案，允许相同内容的幂等重试。
    if (
        previous
        and previous.revision
        and (
            revision < previous.revision
            or (
                revision == previous.revision
                and payload.user_answer is not None
                and payload.user_answer != previous.user_answer
            )
        )
    ):
        raise BizError(ErrorCode.EXAM_STATE_CONFLICT, "答案版本冲突，请重新进入考试核对答案")
    seconds = payload.time_spent_sec
    if previous and seconds is not None:
        seconds = max(seconds, previous.time_spent_sec or 0)
    await sub_repo.upsert_answer(
        db,
        revision=revision,
        submission_id=submission.id,
        question_id=question.id,
        user_answer=payload.user_answer,
        time_spent_sec=seconds,
    )
    await db.commit()
    answered = await sub_repo.count_answers(db, submission.id)
    return {
        "saved": True,
        "revision": revision,
        "answered": answered,
        "deadline": to_iso8601(_deadline(exam, submission)),
    }


async def submit_exam(db: AsyncSession, token: str, payload: SubmitExamRequest) -> dict[str, Any]:
    """提交答卷并判分。"""
    exam = await require_exam_for_take(db, token)
    submission = await load_submission(db, exam, payload.submission_token)

    await sub_repo.lock_submission(db, submission.id)
    await db.refresh(submission)
    if int(submission.status) != int(SubmissionStatus.IN_PROGRESS):
        raise BizError(ErrorCode.EXAM_ALREADY_SUBMITTED, "答卷已提交")

    await _finalize_submission(db, exam, submission)
    await db.commit()
    await db.refresh(submission)
    payload_out = _submission_result_payload(submission)
    # 交卷通知（可选）需要考生信息；响应体带上也无妨——考生本人刚提交，信息透明
    participant = await sub_repo.get_participant(db, submission.participant_id)
    payload_out["exam_id"] = exam.id
    payload_out["name"] = participant.name if participant else ""
    payload_out["student_no"] = participant.student_no if participant else ""
    return payload_out


async def _finalize_submission(db: AsyncSession, exam: Exam, submission: ExamSubmission) -> None:
    """逐题判分、汇总总分并落定状态。提交与超时自动提交共用。"""
    await sub_repo.lock_submission(db, submission.id)
    questions = await repo.list_questions(db, exam.id)
    existing = {item.question_id: item for item in await sub_repo.list_answers(db, submission.id)}

    total = Decimal("0")
    needs_review = False
    for question in questions:
        answer = existing.get(question.id)
        if answer is None:
            # 未作答的题也要落一条记录，否则统计时无法区分「未答」与「不存在」。
            # 直接构造对象而不再走 upsert_answer：这些题目的作答状态上面已经批量
            # 查过，upsert 会为每题再查一次库（100 题全未答就是 100 次往返）。
            answer = sub_repo.build_answer(
                submission_id=submission.id,
                question_id=question.id,
                user_answer=None,
            )
            db.add(answer)
        result = judge_answer(
            question_type=int(question.type),
            reference_answer=question.answer,
            analysis=question.analysis,
            score=question.score,
            user_answer=answer.user_answer,
        )
        answer.score = result.score
        answer.auto_scored = result.auto_scored
        answer.needs_manual_review = result.needs_manual_review
        total += result.score
        needs_review = needs_review or result.needs_manual_review

    # 落定状态用**条件 UPDATE**，而不是给 ORM 对象赋值后 flush。
    #
    # 「赋值 + flush」是读-改-写：并发提交时（考生双击提交按钮，或手动提交与
    # 心跳触发的超时自动提交撞在一起）两个请求都读到 IN_PROGRESS、各判一遍分，
    # 后到的那个会把 submitted_at 往后推。这里把「仍处于进行中」作为写入条件，
    # 只有第一个能改成功；后到的 rowcount == 0，直接按「已提交」拒绝，
    # 调用方抛错后事务回滚，本次判分结果一并丢弃。
    claimed = await db.execute(
        update(ExamSubmission)
        .where(
            ExamSubmission.id == submission.id,
            ExamSubmission.status == int(SubmissionStatus.IN_PROGRESS),
        )
        .values(
            total_score=total,
            submitted_at=utc_now_naive(),
            status=int(
                SubmissionStatus.PENDING_REVIEW if needs_review else SubmissionStatus.COMPLETED
            ),
        )
    )
    if affected_rows(claimed) == 0:
        raise BizError(ErrorCode.EXAM_ALREADY_SUBMITTED, "答卷已提交")
    await db.flush()
    # 分数与提交状态变了，统计缓存必须失效（调用方随后 commit；
    # 若事务回滚，这里只是白白触发一次重算，无副作用）
    invalidate_exam_stats(exam.id)


def _submission_result_payload(submission: ExamSubmission) -> dict[str, Any]:
    return {
        "submission_id": submission.id,
        "status": int(submission.status),
        "status_label": SUBMISSION_STATUS_LABELS.get(int(submission.status), "未知"),
        "total_score": float(submission.total_score or 0),
        "started_at": to_iso8601(submission.started_at),
        "submitted_at": to_iso8601(submission.submitted_at),
    }


# ---------------- 成绩查询（规划书 11.12） ----------------


def _answer_row(
    answer: Any,
    questions: dict[int, Any],
    *,
    include_reference: bool = False,
) -> dict[str, Any]:
    """逐题明细行，考生端成绩与后台评判详情共用。

    ``include_reference=False``（考生端）不带参考答案与作答原文——考完就把答案
    传出去不合适；只给 ``answered`` 布尔。``True``（后台评判）则带上 id、参考答案、
    作答原文、自动判分标记与耗时，评判页要用全量。
    """
    question = questions.get(answer.question_id)
    row: dict[str, Any] = {
        "question_id": answer.question_id,
        "order_no": question.order_no if question else 0,
        "type": int(question.type) if question else 0,
        "type_label": (
            QUESTION_TYPE_LABELS.get(int(question.type), "未知") if question else "未知"
        ),
        "stem": question.stem if question else "",
        "max_question_score": float(question.score or 0) if question else 0.0,
        "score": float(answer.score or 0),
        "needs_manual_review": bool(answer.needs_manual_review),
        "reviewer_comment": answer.reviewer_comment,
    }
    if include_reference:
        row["id"] = answer.id
        row["reference_answer"] = question.answer if question else None
        row["user_answer"] = answer.user_answer
        row["auto_scored"] = bool(answer.auto_scored)
        row["time_spent_sec"] = answer.time_spent_sec
    else:
        row["answered"] = bool((answer.user_answer or "").strip())
    return row


async def get_result(db: AsyncSession, token: str, *, student_no: str, name: str) -> dict[str, Any]:
    """考生凭原 token + 姓名与学号查看本人成绩与评语。

    **双字段校验 + 统一错误文案**：避免仅靠学号遍历花名册与成绩；
    **不返回标准答案**，避免考完就把题目答案传出去。
    """
    exam = await require_exam_for_take(db, token)
    if int(exam.status) == int(ExamStatus.UNPUBLISHED):
        raise BizError(ErrorCode.EXAM_NOT_FOUND)
    participant = await sub_repo.get_participant_by_student_no(db, exam.id, student_no.strip())
    if participant is None or participant.name != name.strip():
        raise BizError(ErrorCode.EXAM_PARTICIPANT_NOT_FOUND, "未找到匹配的考生或暂无可查询成绩")
    submission = await sub_repo.get_submission_by_participant(db, exam.id, participant.id)
    if submission is None:
        raise BizError(ErrorCode.EXAM_PARTICIPANT_NOT_FOUND, "未找到匹配的考生或暂无可查询成绩")
    if int(submission.status) == int(SubmissionStatus.IN_PROGRESS):
        if int(exam.status) != int(ExamStatus.RUNNING) or _is_expired(
            exam, submission, utc_now_naive()
        ):
            try:
                await _finalize_submission(db, exam, submission)
                await db.commit()
                await db.refresh(submission)
            except BizError:
                await db.rollback()
                exam = await require_exam_for_take(db, token)
                submission = await sub_repo.get_submission_by_participant(
                    db, exam.id, participant.id
                )
                if submission is None or int(submission.status) == int(
                    SubmissionStatus.IN_PROGRESS
                ):
                    raise
        else:
            raise BizError(ErrorCode.EXAM_STATE_CONFLICT, "答卷尚未提交，暂无成绩")

    questions = {item.id: item for item in await repo.list_questions(db, exam.id)}
    answers = await sub_repo.list_answers(db, submission.id)
    max_score = sum(((item.score or Decimal("0")) for item in questions.values()), Decimal("0"))

    payload = _submission_result_payload(submission)
    payload.update(
        {
            "title": exam.title,
            "name": participant.name,
            "student_no": participant.student_no,
            "max_score": float(max_score),
            "answers": [_answer_row(answer, questions) for answer in answers],
        }
    )
    return payload


# ---------------- 后台：成绩与评判 ----------------


async def list_submissions(
    db: AsyncSession,
    exam_id: int,
    params: PageParams,
    *,
    pending_only: bool = False,
) -> tuple[list[dict[str, Any]], int]:
    """成绩列表（分页）。

    `pending_only=True` 时只列待评判的答卷——「待评判」队列与「全部答卷」共用
    同一套组装逻辑，差别只在过滤条件，没必要写两份。
    """
    exam = await repo.get_exam(db, exam_id)
    if exam is None or exam.deleted_at is not None:
        raise BizError(ErrorCode.EXAM_NOT_FOUND)

    submissions, total = await sub_repo.paginate_submissions(
        db, exam_id, params, pending_only=pending_only
    )
    if not submissions:
        return [], total

    # 只取**当页**需要的名单：原来拉全场名单只为查当页这几行
    participants = {
        item.id: item
        for item in await sub_repo.list_participants_by_ids(
            db, [item.participant_id for item in submissions]
        )
    }
    questions = await repo.list_questions(db, exam_id)
    max_score = float(sum(((item.score or Decimal("0")) for item in questions), Decimal("0")))
    # 批量统计待评判数量：原来每行一次查询，一页 20 行就是 20 次
    pending_counts = await sub_repo.count_pending_reviews_by_submission(
        db, [item.id for item in submissions]
    )

    rows: list[dict[str, Any]] = []
    for submission in submissions:
        participant = participants.get(submission.participant_id)
        rows.append(
            {
                **_submission_result_payload(submission),
                "participant_id": submission.participant_id,
                "name": participant.name if participant else "",
                "student_no": participant.student_no if participant else "",
                "max_score": max_score,
                "pending_review_count": pending_counts.get(submission.id, 0),
            }
        )
    return rows, total


async def get_submission_detail(db: AsyncSession, submission_id: int) -> dict[str, Any]:
    submission = await sub_repo.get_submission(db, submission_id)
    if submission is None:
        raise BizError(ErrorCode.EXAM_NOT_FOUND, "答卷不存在")

    participant = await sub_repo.get_participant(db, submission.participant_id)
    questions = {item.id: item for item in await repo.list_questions(db, submission.exam_id)}
    answers = await sub_repo.list_answers(db, submission.id)

    payload = _submission_result_payload(submission)
    payload.update(
        {
            "exam_id": submission.exam_id,
            "name": participant.name if participant else "",
            "student_no": participant.student_no if participant else "",
            "answers": [
                _answer_row(answer, questions, include_reference=True) for answer in answers
            ],
        }
    )
    return payload


async def score_answer(
    db: AsyncSession, answer_id: int, payload: ScoreAnswerRequest
) -> dict[str, Any]:
    """人工评分并重算答卷总分。"""
    answer = await sub_repo.get_answer(db, answer_id)
    if answer is None:
        raise BizError(ErrorCode.EXAM_NOT_FOUND, "作答记录不存在")

    submission = await sub_repo.get_submission(db, answer.submission_id)
    if submission is None:
        raise BizError(ErrorCode.EXAM_NOT_FOUND, "答卷不存在")
    if int(submission.status) == int(SubmissionStatus.IN_PROGRESS):
        raise BizError(ErrorCode.EXAM_STATE_CONFLICT, "答卷尚未提交，不能评分")

    question = await repo.get_question(db, answer.question_id)
    if question is None:
        raise BizError(ErrorCode.EXAM_NOT_FOUND, "题目不存在")

    full_score = Decimal(str(question.score or 0))
    if payload.score > full_score:
        raise BizError(ErrorCode.PARAM_INVALID, f"分数不能超过该题满分 {full_score:g}")

    answer.score = payload.score
    answer.reviewer_comment = payload.comment
    answer.needs_manual_review = False
    answer.auto_scored = False
    await db.flush()

    answers = await sub_repo.list_answers(db, submission.id)
    submission.total_score = sum(((item.score or Decimal("0")) for item in answers), Decimal("0"))
    # 还有未评的题就保持「待评判」，全部评完自动置「已完成」
    if not any(item.needs_manual_review for item in answers):
        submission.status = int(SubmissionStatus.COMPLETED)

    await db.commit()
    await db.refresh(submission)
    invalidate_exam_stats(submission.exam_id)
    return _submission_result_payload(submission)


def is_exam_mode(exam: Exam) -> bool:
    return int(exam.mode) == int(ExamMode.EXAM)


async def settle_expired_submissions(db: AsyncSession, exam_id: int) -> dict[str, int]:
    """批量结算「已超时但仍处于进行中」的答卷。

    超时自动提交是**惰性**的——只在考生下一次交互（保存作答 / 取题 / 提交）时触发。
    考生关掉页面后就不再交互，答卷会永远停在「进行中」：后台看到一批假的进行中、
    参考率偏低、导出状态也不准。

    本函数由管理端**按需触发**（面板上一个按钮），不引入后台调度器——与「无调度器、
    超时惰性判定」的既有取舍一致。
    """
    exam = await repo.get_exam(db, exam_id)
    if exam is None or exam.deleted_at is not None:
        raise BizError(ErrorCode.EXAM_NOT_FOUND)

    now = utc_now_naive()
    settled = 0
    skipped = 0

    submission_ids = [
        item.id
        for item in await sub_repo.list_submissions(db, exam_id)
        if int(item.status) == int(SubmissionStatus.IN_PROGRESS)
        and (int(exam.status) != int(ExamStatus.RUNNING) or _is_expired(exam, item, now))
    ]
    for submission_id in submission_ids:
        submission = await sub_repo.get_submission(db, submission_id)
        if submission is None or int(submission.status) != int(SubmissionStatus.IN_PROGRESS):
            continue
        try:
            await _finalize_submission(db, exam, submission)
            await db.commit()
            settled += 1
        except BizError:
            # 并发下已被别的请求结算（条件 UPDATE 未命中），回滚后需重查 exam 以免 ORM 过期触发 MissingGreenlet
            await db.rollback()
            refreshed_exam = await repo.get_exam(db, exam_id)
            if refreshed_exam is None:
                break
            exam = refreshed_exam
            skipped += 1

    return {"settled": settled, "skipped": skipped}
