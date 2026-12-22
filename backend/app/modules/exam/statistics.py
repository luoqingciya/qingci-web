"""统计计算薄封装：数值计算、排名、区分度与报告装配均由 Rust `qingci_accel` 实现。"""

from __future__ import annotations

import json
from dataclasses import dataclass
from datetime import datetime
from decimal import Decimal
from typing import Any

from app.core import accel
from app.core.utils import to_iso8601

DEFAULT_PASS_RATIO = Decimal("0.6")
DISCRIMINATION_RATIO = Decimal("0.27")
SCORE_BANDS: tuple[tuple[str, Decimal, Decimal], ...] = (
    ("＜60%", Decimal("0"), Decimal("60")),
    ("60–69%", Decimal("60"), Decimal("70")),
    ("70–79%", Decimal("70"), Decimal("80")),
    ("80–89%", Decimal("80"), Decimal("90")),
    ("≥90%", Decimal("90"), Decimal("100")),
)


@dataclass(frozen=True, slots=True)
class QuestionInfo:
    """一道题的静态信息。"""

    id: int
    order_no: int
    type: int
    score: Decimal
    knowledge_tags: tuple[str, ...] = ()


@dataclass(frozen=True, slots=True)
class AnswerInfo:
    """某份答卷里某道题的作答结果。"""

    question_id: int
    score: Decimal
    answered: bool
    time_spent_sec: int | None = None


@dataclass(frozen=True, slots=True)
class SubmissionInfo:
    """一份已提交的答卷（含其全部作答）。"""

    submission_id: int
    participant_id: int
    student_no: str
    name: str
    status: int
    total_score: Decimal
    submitted_at: datetime | None
    answers: tuple[AnswerInfo, ...] = ()


def _serialize_questions(questions: list[QuestionInfo]) -> str:
    return json.dumps(
        [
            {
                "id": int(q.id),
                "order_no": int(q.order_no),
                "type": int(q.type),
                "score": str(q.score),
                "knowledge_tags": list(q.knowledge_tags),
            }
            for q in questions
        ],
        ensure_ascii=False,
    )


def _serialize_submissions(submissions: list[SubmissionInfo]) -> str:
    return json.dumps(
        [
            {
                "submission_id": int(s.submission_id),
                "participant_id": int(s.participant_id),
                "student_no": s.student_no,
                "name": s.name,
                "status": int(s.status),
                "total_score": str(s.total_score),
                "submitted_at": to_iso8601(s.submitted_at),
                "answers": [
                    {
                        "question_id": int(a.question_id),
                        "score": str(a.score),
                        "answered": bool(a.answered),
                        "time_spent_sec": a.time_spent_sec,
                    }
                    for a in s.answers
                ],
            }
            for s in submissions
        ],
        ensure_ascii=False,
    )


def mean(values: list[Decimal]) -> Decimal | None:
    return accel.stats_mean([str(v) for v in values])


def median(values: list[Decimal]) -> Decimal | None:
    return accel.stats_median([str(v) for v in values])


def population_std(values: list[Decimal]) -> Decimal | None:
    return accel.stats_population_std([str(v) for v in values])


def rate(numerator: int | Decimal, denominator: int | Decimal) -> Decimal | None:
    return accel.stats_rate(str(numerator), str(denominator))


def resolve_pass_score(exam_pass_score: Decimal | None, max_score: Decimal) -> Decimal:
    explicit = str(exam_pass_score) if exam_pass_score is not None else None
    return accel.stats_resolve_pass_score(explicit, str(max_score))


def score_distribution(scores: list[Decimal], max_score: Decimal) -> list[dict[str, Any]]:
    raw = accel.stats_score_distribution_json([str(v) for v in scores], str(max_score))
    return json.loads(raw)  # type: ignore[no-any-return]


def discrimination_group_size(count: int, ratio: Decimal = DISCRIMINATION_RATIO) -> int:
    return accel.stats_discrimination_group_size(count, str(ratio))


def build_exam_statistics(
    questions: list[QuestionInfo],
    submissions: list[SubmissionInfo],
    *,
    participant_count: int,
    exam_pass_score: Decimal | None = None,
) -> dict[str, Any]:
    explicit = str(exam_pass_score) if exam_pass_score is not None else None
    raw = accel.build_exam_statistics_json(
        _serialize_questions(questions),
        _serialize_submissions(submissions),
        participant_count,
        explicit,
    )
    return json.loads(raw)  # type: ignore[no-any-return]


def knowledge_mastery(
    questions: list[QuestionInfo], submissions: list[SubmissionInfo]
) -> list[dict[str, Any]]:
    raw = accel.knowledge_mastery_json(
        _serialize_questions(questions),
        _serialize_submissions(submissions),
    )
    return json.loads(raw)  # type: ignore[no-any-return]


def rank_submissions(submissions: list[SubmissionInfo]) -> dict[int, dict[str, Any]]:
    data: dict[str, dict[str, Any]] = json.loads(
        accel.rank_submissions_json(_serialize_submissions(submissions))
    )
    return {int(k): v for k, v in data.items()}


def build_student_report(
    questions: list[QuestionInfo],
    submissions: list[SubmissionInfo],
    submission_id: int,
) -> dict[str, Any]:
    raw = accel.build_student_report_json(
        _serialize_questions(questions),
        _serialize_submissions(submissions),
        submission_id,
    )
    return json.loads(raw)  # type: ignore[no-any-return]
