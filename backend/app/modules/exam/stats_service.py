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

from decimal import Decimal
from typing import Any

from sqlalchemy.ext.asyncio import AsyncSession

from app.core.errors import BizError, ErrorCode
from app.core.utils import to_iso8601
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


async def _require_exam(db: AsyncSession, exam_id: int) -> Exam:
    exam = await repo.get_exam(db, exam_id)
    if exam is None or exam.deleted_at is not None:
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


async def _load(
    db: AsyncSession, exam_id: int
) -> tuple[Exam, list[stats.QuestionInfo], list[stats.SubmissionInfo], int]:
    """装配统计输入：题目、**已提交**的答卷、名单人数。"""
    exam = await _require_exam(db, exam_id)
    questions = await repo.list_questions(db, exam_id)
    participants = await sub_repo.list_participants(db, exam_id)
    participant_map = {item.id: item for item in participants}
    answers_map = await sub_repo.list_answers_by_exam(db, exam_id)

    submissions = [
        item
        for item in await sub_repo.list_submissions(db, exam_id)
        if int(item.status) in _SUBMITTED_STATUSES
    ]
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


async def get_exam_statistics(db: AsyncSession, exam_id: int) -> dict[str, Any]:
    """单场考试统计（实时计算 + 快照落库）。"""
    exam, questions, submissions, participant_count = await _load(db, exam_id)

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
    payload["shared_identities"] = await detect_shared_identities(db, exam_id)

    await _persist_snapshot(db, exam_id, payload)
    await db.commit()
    return payload


async def get_student_report(db: AsyncSession, exam_id: int, submission_id: int) -> dict[str, Any]:
    """单考生报告（规划书 11.7），合并监考数据。"""
    exam, questions, submissions, participant_count = await _load(db, exam_id)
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


async def detect_shared_identities(db: AsyncSession, exam_id: int) -> dict[str, Any]:
    """同一 IP / 同一指纹下出现多个学号（规划书 11.10 的「行为异常标记」）。

    只做**标记**不做判定：机房共用出口 IP 是常态，一个 IP 下几十个学号完全正常。
    真正可疑的是「同一 IP **且**同一指纹」下出现多个学号——那意味着同一台设备
    换了学号登录，因此额外给出 ``strong`` 组。
    """
    infos = await proctor_repo.list_client_info(db, exam_id)
    submissions = {item.id: item for item in await sub_repo.list_submissions(db, exam_id)}
    participants = {item.id: item for item in await sub_repo.list_participants(db, exam_id)}

    def student_no_of(submission_id: int) -> str:
        submission = submissions.get(submission_id)
        if submission is None:
            return ""
        participant = participants.get(submission.participant_id)
        return participant.student_no if participant else ""

    by_ip: dict[str, set[str]] = {}
    by_fingerprint: dict[str, set[str]] = {}
    by_pair: dict[tuple[str, str], set[str]] = {}
    for info in infos:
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
