"""统计与分析的业务装配（规划书 11.7 / 11.10）。

分工：:mod:`app.modules.exam.statistics` 只做纯计算，本模块负责把数据库里的
ORM 对象转成它的输入 dataclass，再把结果落库到 ``exam_stats`` / ``question_stats``。

两个刻意的决策：

- **统计一律实时计算**。快照表只存规划书规定的那几个字段（知识点掌握度、及格线、
  待评判数都不在其中），若靠「快照 + 过期判定」就要额外加列并定义过期规则；
  而「重新评分」不会改动 ``submitted_at``，任何基于时间戳的过期判定都会漏判。
  班级规模下一次全量读取的成本远低于这个复杂度，所以 GET 直接算。
- **算完顺手 upsert 快照**。这样归档与导出能读到一份结构化结果，规划书定义的表
  也不会沦为死 schema。写入是幂等覆盖，代价可以接受。
"""

from __future__ import annotations

import copy
from collections import defaultdict
from decimal import Decimal
from typing import Any

from sqlalchemy.exc import IntegrityError
from sqlalchemy.ext.asyncio import AsyncSession

from app.core.cache import SimpleCache
from app.core.errors import BizError, ErrorCode
from app.core.utils import to_iso8601, utc_now_naive
from app.modules.exam import proctor_repository as proctor_repo
from app.modules.exam import repository as repo
from app.modules.exam import statistics as stats
from app.modules.exam import submission_repository as sub_repo
from app.modules.exam.models import (
    QUESTION_TYPE_LABELS,
    Exam,
    ExamQuestion,
)
from app.modules.exam.proctor_models import ProctorEventType
from app.modules.exam.submission_models import (
    SUBMISSION_STATUS_LABELS,
    ExamAnswer,
    ExamParticipant,
    ExamSubmission,
    SubmissionStatus,
)

#: 学生状态：进行中的答卷不进入统计
_SUBMITTED_STATUSES = (
    int(SubmissionStatus.PENDING_REVIEW),
    int(SubmissionStatus.COMPLETED),
)


async def _require_exam_for_stats(
    db: AsyncSession, exam_id: int, *, allow_deleted: bool = False
) -> Exam:
    """取考试。

    ``allow_deleted`` 只给导出用：**回收站里的考试仍可导出**。
    「先软删 → 导出留底 → 确认无误再彻底删」正是两步删除的正常用法，
    若导出也按「已删除即不存在」处理，用户就没机会在删之前留一份底。
    统计页与单人报告则是实时工作视图，已删除的一律 404。
    """
    exam = await repo.get_exam(db, exam_id)
    if exam is None or (exam.deleted_at is not None and not allow_deleted):
        raise BizError(ErrorCode.EXAM_NOT_FOUND)
    return exam


def _to_question_info(question: ExamQuestion) -> stats.QuestionInfo:
    tags = question.knowledge_tags or []
    return stats.QuestionInfo(
        id=question.id,
        order_no=question.order_no,
        type=int(question.type),
        score=Decimal(str(question.score or 0)),
        knowledge_tags=tuple(str(tag) for tag in tags),
    )


def _to_submission_info(
    submission: ExamSubmission,
    participant: ExamParticipant | None,
    answers: list[ExamAnswer],
) -> stats.SubmissionInfo:
    return stats.SubmissionInfo(
        submission_id=submission.id,
        participant_id=submission.participant_id,
        student_no=participant.student_no if participant else "",
        name=participant.name if participant else "",
        status=int(submission.status),
        total_score=Decimal(str(submission.total_score or 0)),
        submitted_at=submission.submitted_at,
        answers=tuple(
            stats.AnswerInfo(
                question_id=answer.question_id,
                score=Decimal(str(answer.score or 0)),
                # 空串与纯空白都不算已作答，与面板的口径保持一致
                answered=bool((answer.user_answer or "").strip()),
                time_spent_sec=answer.time_spent_sec,
            )
            for answer in answers
        ),
    )


async def _load(db: AsyncSession, exam_id: int, *, allow_deleted: bool = False) -> tuple[
    Exam,
    list[stats.QuestionInfo],
    list[stats.SubmissionInfo],
    int,
    list[ExamSubmission],
    list[ExamParticipant],
]:
    """装配统计输入：题目、**已提交**的答卷、名单人数。

    后两项是原始 ORM 名单/答卷（含进行中的），供 ``detect_shared_identities``
    等「需要全量名单」的装配步骤复用——同一请求内不要再查第二遍。
    """
    exam = await _require_exam_for_stats(db, exam_id, allow_deleted=allow_deleted)
    questions = await repo.list_questions(db, exam_id)
    participants = await sub_repo.list_participants(db, exam_id)
    participant_map = {item.id: item for item in participants}
    answers_map = await sub_repo.list_answers_by_exam(db, exam_id)

    all_submissions = await sub_repo.list_submissions(db, exam_id)
    submissions = [item for item in all_submissions if int(item.status) in _SUBMITTED_STATUSES]
    infos = [
        _to_submission_info(
            item, participant_map.get(item.participant_id), answers_map.get(item.id, [])
        )
        for item in submissions
    ]
    return (
        exam,
        [_to_question_info(item) for item in questions],
        infos,
        len(participants),
        all_submissions,
        participants,
    )


async def _persist_snapshot(db: AsyncSession, exam_id: int, payload: dict[str, Any]) -> None:
    """把规划书规定的快照字段落库（幂等覆盖）。"""
    summary = payload["summary"]
    await proctor_repo.replace_exam_stats(
        db,
        exam_id,
        {
            "participant_count": summary["participant_count"],
            "submitted_count": summary["submitted_count"],
            "avg_score": _decimal_or_none(summary["avg_score"]),
            "median_score": _decimal_or_none(summary["median_score"]),
            "std_score": _decimal_or_none(summary["std_score"]),
            # 规划书 5.6 的 max_score / min_score 指「最高分 / 最低分」，不是卷面满分
            "max_score": _decimal_or_none(summary["highest_score"]),
            "min_score": _decimal_or_none(summary["lowest_score"]),
            "pass_rate": _decimal_or_none(summary["pass_rate"]),
            "score_distribution": summary["score_distribution"],
        },
    )
    await proctor_repo.replace_question_stats(
        db,
        exam_id,
        [
            {
                "question_id": row["question_id"],
                "answered_count": row["answered_count"],
                "correct_count": row["correct_count"],
                "avg_score_rate": _decimal_or_none(row["avg_score_rate"]),
                "discrimination": _decimal_or_none(row["discrimination"]),
            }
            for row in payload["questions"]
        ],
    )


def _decimal_or_none(value: float | None) -> Decimal | None:
    return None if value is None else Decimal(str(value))


#: 统计结果进程内缓存。统计页与导出都走全量重算 + 落快照，班级规模下一次
#: 全量读取并不贵，但统计页刷新、导出三连发会把它放大好几倍；写路径主动
#: 失效（见 ``invalidate_exam_stats``），TTL 只是兜底。
_STATS_CACHE: SimpleCache[dict[str, Any]] = SimpleCache(ttl=60, maxsize=256)


def invalidate_exam_stats(exam_id: int) -> None:
    """答卷提交 / 人工评分 / 名单与考试信息变更后调用。

    让统计页下一次刷新重新计算。多 worker 下其它进程最多沿用旧值到 TTL 到期，
    与 ``core/cache`` 的既有取舍一致。
    """
    _STATS_CACHE.invalidate(exam_id)


async def get_exam_statistics(
    db: AsyncSession, exam_id: int, *, allow_deleted: bool = False
) -> dict[str, Any]:
    """单场考试统计（实时计算 + 快照落库）。

    返回体同时供三处使用：统计页展示、导出中心生成文件、单考生报告取排名。
    因此 ``students`` 里把排名、百分位、监考计数与设备信息一并装配好——
    三处各查一遍数据库既慢又容易口径漂移。

    读路径带 60 秒缓存：命中时直接返回**深拷贝**（导出会往返回体里追加字段，
    若返回共享对象会把缓存污染掉），且跳过快照落库——落库本身就是这份缓存
    想省掉的开销之一。
    """
    cached = _STATS_CACHE.get(exam_id)
    if cached is not None:
        return copy.deepcopy(cached)

    exam, questions, submissions, participant_count, raw_submissions, participants = await _load(
        db, exam_id, allow_deleted=allow_deleted
    )

    payload = stats.build_exam_statistics(
        questions,
        submissions,
        participant_count=participant_count,
        exam_pass_score=exam.pass_score,
    )
    payload["exam"] = {
        "id": exam.id,
        "title": exam.title,
        "mode": int(exam.mode),
        "status": int(exam.status),
        "pass_score": float(exam.pass_score) if exam.pass_score is not None else None,
    }
    # client_info 是本请求的第三块共享输入：detect_shared_identities 与
    # _build_student_rows 都要用，查一次传下去即可
    client_infos = await proctor_repo.list_client_info(db, exam.id)
    shared = await detect_shared_identities(
        db,
        exam_id,
        client_infos=client_infos,
        submissions=raw_submissions,
        participants=participants,
    )
    payload["shared_identities"] = shared
    payload["students"] = await _build_student_rows(
        db, exam, questions, submissions, shared, client_infos=client_infos
    )

    await _persist_snapshot_or_retry(db, exam_id, payload)
    if exam.deleted_at is None:
        _STATS_CACHE.set(exam_id, copy.deepcopy(payload))
    return payload


async def _persist_snapshot_or_retry(
    db: AsyncSession, exam_id: int, payload: dict[str, Any]
) -> None:
    """落快照，撞唯一键时退化成「更新」再提交一次。

    并发场景：两个标签页同时打开统计页，都读到「还没有 exam_stats 行」，
    都走 INSERT —— 后提交的那个撞 ``uq_exam_stats_exam`` 抛 500。
    第二次调用时行已经存在，必然走 UPDATE 分支，因此重试一次即可收敛。
    """
    try:
        await _persist_snapshot(db, exam_id, payload)
        await db.commit()
    except IntegrityError:
        await db.rollback()
        await _persist_snapshot(db, exam_id, payload)
        await db.commit()


async def _build_student_rows(
    db: AsyncSession,
    exam: Exam,
    questions: list[stats.QuestionInfo],
    submissions: list[stats.SubmissionInfo],
    shared: dict[str, Any],
    *,
    client_infos: list | None = None,
) -> list[dict[str, Any]]:
    """逐生一行：分数与排名 + 监考计数 + 设备信息（导出 Sheet1/Sheet4 直接用）。"""
    ranking = stats.rank_submissions(submissions)
    max_score = float(sum((item.score for item in questions), Decimal("0")))

    event_counts = await proctor_repo.count_events_grouped(db, exam.id)
    # 预按答卷分组：下面逐生取计数，若每次都全量扫 event_counts 是 O(人×事件)
    counts_by_submission: dict[int, dict[str, int]] = defaultdict(dict)
    for (submission_id, event_type), count in event_counts.items():
        counts_by_submission[submission_id][event_type] = count

    if client_infos is None:
        client_infos = await proctor_repo.list_client_info(db, exam.id)
    clients = {item.submission_id: item for item in client_infos}
    # 统计页与导出只要抓拍 id（前端凭 id 走鉴权接口取图），不必拖整行
    snapshot_ids = await proctor_repo.snapshot_ids_grouped(db, exam.id)

    flagged = set(shared.get("flagged_student_nos") or [])
    rows: list[dict[str, Any]] = []
    for item in submissions:
        counts = counts_by_submission.get(item.submission_id, {})
        client = clients.get(item.submission_id)
        placement = ranking.get(item.submission_id, {})
        rows.append(
            {
                "submission_id": item.submission_id,
                "student_no": item.student_no,
                "name": item.name,
                "status": item.status,
                "status_label": SUBMISSION_STATUS_LABELS.get(item.status, "未知"),
                "total_score": float(item.total_score),
                "max_score": max_score,
                "rank": placement.get("rank"),
                "percentile": placement.get("percentile"),
                "submitted_at": to_iso8601(item.submitted_at),
                "tab_hidden_count": counts.get(ProctorEventType.TAB_HIDDEN, 0),
                "window_blur_count": counts.get(ProctorEventType.WINDOW_BLUR, 0),
                "anomaly_count": sum(
                    count
                    for event_type, count in counts.items()
                    if event_type in ProctorEventType.ANOMALY_TYPES
                ),
                "snapshot_count": len(snapshot_ids.get(item.submission_id, [])),
                "snapshot_ids": snapshot_ids.get(item.submission_id, []),
                "ip": client.ip if client else None,
                "browser": _join_version(
                    client.browser_name if client else None,
                    client.browser_version if client else None,
                ),
                "os": _join_version(
                    client.os_name if client else None,
                    client.os_version if client else None,
                ),
                "device_type": client.device_type if client else None,
                "fingerprint": client.fingerprint if client else None,
                # 同一 IP/指纹下出现多学号时标记，供导出 Sheet4 与统计页高亮
                "flagged": item.student_no in flagged,
            }
        )
    rows.sort(key=lambda row: (row["rank"] or 0, row["student_no"]))
    return rows


def _join_version(name: str | None, version: str | None) -> str | None:
    parts = [part for part in (name, version) if part]
    return " ".join(parts) if parts else None


async def get_full_export(db: AsyncSession, exam_id: int) -> dict[str, Any]:
    """导出用的完整数据：统计 + 逐生行 + 题库原文 + 逐题作答明细。

    比统计接口多两块，因为 JSON 导出的定位是「完整原始数据，供二次分析」：
    没有题库原文与逐题作答，拿到的人无法复核判分。
    """
    payload = await get_exam_statistics(db, exam_id, allow_deleted=True)
    exam = await _require_exam_for_stats(db, exam_id, allow_deleted=True)

    questions = await repo.list_questions(db, exam_id)
    payload["question_bank"] = [
        {
            "id": item.id,
            "order_no": item.order_no,
            "type": int(item.type),
            "type_label": QUESTION_TYPE_LABELS.get(int(item.type), "未知"),
            "stem": item.stem,
            "options": list(item.options or []),
            "answer": item.answer,
            "analysis": item.analysis,
            "knowledge_tags": list(item.knowledge_tags or []),
            "score": float(item.score or 0),
        }
        for item in questions
    ]

    answers_map = await sub_repo.list_answers_by_exam(db, exam_id)
    order_of = {item.id: item.order_no for item in questions}
    payload["submissions"] = [
        {
            "submission_id": submission_id,
            "answers": [
                {
                    "question_id": answer.question_id,
                    "order_no": order_of.get(answer.question_id, 0),
                    "user_answer": answer.user_answer,
                    "score": float(answer.score or 0),
                    "auto_scored": bool(answer.auto_scored),
                    "needs_manual_review": bool(answer.needs_manual_review),
                    "reviewer_comment": answer.reviewer_comment,
                    "time_spent_sec": answer.time_spent_sec,
                }
                for answer in answers
            ],
        }
        for submission_id, answers in sorted(answers_map.items())
    ]

    payload["generated_at"] = to_iso8601(utc_now_naive())
    payload["exam"]["token"] = exam.token
    return payload


async def get_student_report(db: AsyncSession, exam_id: int, submission_id: int) -> dict[str, Any]:
    """单考生报告（规划书 11.7），合并监考数据。"""
    exam, questions, submissions, participant_count, _, _ = await _load(db, exam_id)
    submission = await sub_repo.get_submission(db, submission_id)
    if submission is None or submission.exam_id != exam.id:
        raise BizError(ErrorCode.EXAM_NOT_FOUND, "答卷不存在")

    if int(submission.status) not in _SUBMITTED_STATUSES:
        raise BizError(ErrorCode.EXAM_STATE_CONFLICT, "答卷尚未提交，暂无报告")

    payload = stats.build_student_report(questions, submissions, submission_id)
    if not payload:
        raise BizError(ErrorCode.EXAM_NOT_FOUND, "答卷不在统计范围内")

    event_counts = await proctor_repo.count_events_grouped(db, exam.id)
    counts: dict[str, int] = {}
    for (sid, event_type), count in event_counts.items():
        if sid == submission_id:
            counts[event_type] = count
    snapshots = await proctor_repo.list_snapshots_for_submission(db, submission_id)

    payload["exam"] = {
        "id": exam.id,
        "title": exam.title,
        "mode": int(exam.mode),
        "participant_count": participant_count,
    }
    payload["proctor"] = {
        "tab_hidden_count": counts.get(ProctorEventType.TAB_HIDDEN, 0),
        "window_blur_count": counts.get(ProctorEventType.WINDOW_BLUR, 0),
        "anomaly_count": sum(
            count
            for event_type, count in counts.items()
            if event_type in ProctorEventType.ANOMALY_TYPES
        ),
        "snapshot_count": len(snapshots),
        "latest_snapshot": (
            {
                "id": snapshots[0].id,
                "url": f"/api/exam/proctor/snapshots/{snapshots[0].id}/file",
                "captured_at": to_iso8601(snapshots[0].captured_at),
            }
            if snapshots
            else None
        ),
    }
    payload["answers"] = await _attach_answers(db, exam.id, submission_id, payload["answers"])
    return payload


async def _attach_answers(
    db: AsyncSession, exam_id: int, submission_id: int, details: list[dict[str, Any]]
) -> list[dict[str, Any]]:
    """把题干、作答原文、参考答案与评语补进逐题明细。

    ``statistics`` 只管分数，报告要给人看，需要题干与原文。
    """
    questions = {item.id: item for item in await repo.list_questions(db, exam_id)}
    answers = {item.question_id: item for item in await sub_repo.list_answers(db, submission_id)}
    rows: list[dict[str, Any]] = []
    for detail in details:
        question = questions.get(detail["question_id"])
        answer = answers.get(detail["question_id"])
        rows.append(
            {
                **detail,
                "type_label": _type_label(question),
                "stem": question.stem if question else "",
                "user_answer": answer.user_answer if answer else None,
                "reference_answer": question.answer if question else None,
                "needs_manual_review": bool(answer.needs_manual_review) if answer else False,
                "reviewer_comment": answer.reviewer_comment if answer else None,
            }
        )
    return rows


def _type_label(question: ExamQuestion | None) -> str:
    if question is None:
        return "未知"
    return QUESTION_TYPE_LABELS.get(int(question.type), "未知")


async def detect_shared_identities(
    db: AsyncSession,
    exam_id: int,
    *,
    client_infos: list | None = None,
    submissions: list[ExamSubmission] | None = None,
    participants: list[ExamParticipant] | None = None,
) -> dict[str, Any]:
    """同一 IP / 同一指纹下出现多个学号（规划书 11.10 的「行为异常标记」）。

    只做**标记**不做判定：机房共用出口 IP 是常态，一个 IP 下几十个学号完全正常。
    真正可疑的是「同一 IP **且**同一指纹」下出现多个学号——那意味着同一台设备
    换了学号登录，因此额外给出 ``strong`` 组。

    三个输入参数可选：调用方（``get_exam_statistics``）在装配阶段已经查过
    同样的数据，传进来可以省掉三次重复查询；单独调用时各自现查。
    """
    if client_infos is None:
        client_infos = await proctor_repo.list_client_info(db, exam_id)
    if submissions is None:
        submissions = await sub_repo.list_submissions(db, exam_id)
    if participants is None:
        participants = await sub_repo.list_participants(db, exam_id)
    submissions_by_id = {item.id: item for item in submissions}
    participants_by_id = {item.id: item for item in participants}

    def student_no_of(submission_id: int) -> str:
        submission = submissions_by_id.get(submission_id)
        if submission is None:
            return ""
        participant = participants_by_id.get(submission.participant_id)
        return participant.student_no if participant else ""

    by_ip: dict[str, set[str]] = {}
    by_fingerprint: dict[str, set[str]] = {}
    by_pair: dict[tuple[str, str], set[str]] = {}
    for info in client_infos:
        student_no = student_no_of(info.submission_id)
        if not student_no:
            continue
        if info.ip:
            by_ip.setdefault(info.ip, set()).add(student_no)
        if info.fingerprint:
            by_fingerprint.setdefault(info.fingerprint, set()).add(student_no)
        if info.ip and info.fingerprint:
            by_pair.setdefault((info.ip, info.fingerprint), set()).add(student_no)

    flagged = {
        student_no
        for groups in (by_ip, by_fingerprint, by_pair)
        for members in groups.values()
        if len(members) > 1
        for student_no in members
    }

    def render(groups: dict[Any, set[str]], key_name: str) -> list[dict[str, Any]]:
        rows: list[dict[str, Any]] = [
            {key_name: key, "student_nos": sorted(members), "count": len(members)}
            for key, members in groups.items()
            if len(members) > 1
        ]
        rows.sort(key=lambda item: item["count"], reverse=True)
        return rows

    strong_rows: list[dict[str, Any]] = [
        {
            "ip": ip,
            "fingerprint": fingerprint,
            "student_nos": sorted(members),
            "count": len(members),
        }
        for (ip, fingerprint), members in by_pair.items()
        if len(members) > 1
    ]
    strong_rows.sort(key=lambda item: item["count"], reverse=True)

    return {
        "ip_groups": render(by_ip, "ip"),
        "fingerprint_groups": render(by_fingerprint, "fingerprint"),
        "strong_groups": strong_rows,
        "flagged_student_nos": sorted(flagged),
    }
