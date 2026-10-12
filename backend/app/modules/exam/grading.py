"""判分逻辑（规划书 11.4）。

严格按规划书的状态机实现：

```
单选 / 多选 / 判断 → 程序精确比对 → 立即出分
填空 / 代码       → 精确比对
     完全一致     → 满分
     不一致       → 标记 needs_manual_review
简答              → 一律标记 needs_manual_review
```

注意「填空/代码不一致」**不是判 0 分**，而是转入人工评判——规划书这样设计是为了允许
部分给分。只有客观题（单选/多选/判断）才会自动判为 0。

**空作答是例外**：不论题型，空作答一律自动记 0 且**不进人工队列**。
否则一场考试结束后，所有没写的简答题都要人工点一遍，待评判列表会被噪声淹没。

本模块是纯函数、不依赖数据库，便于单测覆盖各类题型与边界。
"""

from __future__ import annotations

import re
from dataclasses import dataclass
from decimal import Decimal, InvalidOperation

from app.modules.exam.models import (
    ALWAYS_MANUAL_TYPES,
    CHOICE_TYPES,
    EXACT_MATCH_TYPES,
    QuestionType,
)

# 判断题的等价写法
_TRUE_TOKENS = frozenset({"对", "正确", "是", "true", "t", "yes", "y", "1", "√"})
_FALSE_TOKENS = frozenset({"错", "错误", "否", "false", "f", "no", "n", "0", "×", "x"})

_LETTERS = re.compile(r"[A-Za-z]")
_WHITESPACE = re.compile(r"\s+")


@dataclass(frozen=True, slots=True)
class JudgeResult:
    """判分结果。"""

    auto_scored: bool
    """是否由程序自动判分。"""

    correct: bool | None
    """自动判分时为 ``True``/``False``；需人工评判时为 ``None``。"""

    score: Decimal
    """本次得分。需人工评判时先记 0，待人工评分覆盖。"""

    needs_manual_review: bool
    answer: str | None = None
    analysis: str | None = None


def _normalize_single(value: str) -> str:
    """单选：取首个字母并大写；没有字母时退化为去空白比较。"""
    letters = _LETTERS.findall(value.upper())
    if letters:
        return letters[0]
    return value.strip()


def _normalize_multiple(value: str) -> str:
    """多选：抽取全部字母、去重并排序，使顺序与分隔符不影响判定。

    ``"B,A"``、``"a b"``、``"A、B"`` 归一后都是 ``"AB"``。
    """
    return "".join(sorted(set(_LETTERS.findall(value.upper()))))


def normalize_judge_answer(value: str) -> str:
    """把判断题答案归一为 ``对`` / ``错``；无法识别时原样返回（小写去空白）。"""
    token = value.strip().lower()
    if token in _TRUE_TOKENS:
        return "对"
    if token in _FALSE_TOKENS:
        return "错"
    return token


def _normalize_text(value: str) -> str:
    """填空/代码：去首尾空白、内部空白折叠、忽略大小写。"""
    return _WHITESPACE.sub(" ", value.strip()).casefold()


def _normalize(question_type: int, value: str) -> str:
    if question_type == QuestionType.SINGLE:
        return _normalize_single(value)
    if question_type == QuestionType.MULTIPLE:
        return _normalize_multiple(value)
    if question_type == QuestionType.JUDGE:
        return normalize_judge_answer(value)
    return _normalize_text(value)


def _as_decimal(value: Decimal | int | float | str | None) -> Decimal:
    if value is None:
        return Decimal("0")
    try:
        return Decimal(str(value))
    except (InvalidOperation, ValueError):
        return Decimal("0")


def judge_answer(
    *,
    question_type: int,
    reference_answer: str | None,
    analysis: str | None,
    score: Decimal | int | float | str | None,
    user_answer: str | None,
) -> JudgeResult:
    """按题型判定作答。"""
    full_score = _as_decimal(score)
    submitted = (user_answer or "").strip()

    def manual() -> JudgeResult:
        return JudgeResult(
            auto_scored=False,
            correct=None,
            score=Decimal("0"),
            needs_manual_review=True,
            answer=reference_answer,
            analysis=analysis,
        )

    # 空作答：没有任何可评判的内容，一律记 0 且不进人工队列。
    # 放在最前面是为了让「未作答的简答」也不会污染待评判列表——
    # 否则一场考试结束后，所有没写的简答题都要人工点一遍。
    if not submitted:
        return JudgeResult(
            auto_scored=True,
            correct=False,
            score=Decimal("0"),
            needs_manual_review=False,
            answer=reference_answer,
            analysis=analysis,
        )

    # 简答一律转人工
    if question_type in ALWAYS_MANUAL_TYPES or question_type not in EXACT_MATCH_TYPES:
        return manual()

    matched = _normalize(question_type, submitted) == _normalize(
        question_type, reference_answer or ""
    )

    if question_type in CHOICE_TYPES:
        return JudgeResult(
            auto_scored=True,
            correct=matched,
            score=full_score if matched else Decimal("0"),
            needs_manual_review=False,
            answer=reference_answer,
            analysis=analysis,
        )

    # 填空 / 代码：一致给满分，不一致转人工（不判 0，留出部分给分的空间）
    return JudgeResult(
        auto_scored=matched,
        correct=matched if matched else None,
        score=full_score if matched else Decimal("0"),
        needs_manual_review=not matched,
        answer=reference_answer,
        analysis=analysis,
    )
