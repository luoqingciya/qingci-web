"""判分逻辑薄封装：核心归一化与状态机由 Rust `qingci_accel` 实现。"""

from __future__ import annotations

from dataclasses import dataclass
from decimal import Decimal

from app.core import accel


@dataclass(frozen=True, slots=True)
class JudgeResult:
    """判分结果。"""

    auto_scored: bool
    correct: bool | None
    score: Decimal
    needs_manual_review: bool
    answer: str | None = None
    analysis: str | None = None


def normalize_judge_answer(value: str) -> str:
    """把判断题答案归一为 ``对`` / ``错``；无法识别时原样返回（小写去空白）。"""
    return accel.normalize_judge_answer(value)


def judge_answer(
    *,
    question_type: int,
    reference_answer: str | None,
    analysis: str | None,
    score: Decimal | int | float | str | None,
    user_answer: str | None,
) -> JudgeResult:
    """按题型判定作答。"""
    auto_scored, correct, earned, needs_manual_review = accel.judge_answer(
        question_type=int(question_type),
        reference_answer=reference_answer,
        score=str(score) if score is not None else None,
        user_answer=user_answer,
    )
    return JudgeResult(
        auto_scored=auto_scored,
        correct=correct,
        score=earned,
        needs_manual_review=needs_manual_review,
        answer=reference_answer,
        analysis=analysis,
    )
