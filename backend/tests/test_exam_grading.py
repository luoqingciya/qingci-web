"""判分逻辑单测（规划书 11.4）。

纯函数、不碰数据库，因此可以把各类题型的等价写法与边界都覆盖到。
"""

from __future__ import annotations

from decimal import Decimal

from app.modules.exam.grading import judge_answer, normalize_judge_answer
from app.modules.exam.models import QuestionType


def _judge(
    question_type: int,
    reference: str | None,
    submitted: str | None,
    *,
    score: str = "5",
):
    return judge_answer(
        question_type=question_type,
        reference_answer=reference,
        analysis="解析内容",
        score=Decimal(score),
        user_answer=submitted,
    )


# ---------------- 单选 ----------------


def test_single_correct_is_case_insensitive() -> None:
    result = _judge(QuestionType.SINGLE, "A", "a")

    assert result.correct is True
    assert result.score == Decimal("5")
    assert result.auto_scored is True
    assert result.needs_manual_review is False


def test_single_accepts_option_text_prefix() -> None:
    # 归一化取首个字母，因此 "A. pip" 也能判对
    assert _judge(QuestionType.SINGLE, "A", "A. pip").correct is True


def test_single_wrong_answer_scores_zero() -> None:
    result = _judge(QuestionType.SINGLE, "A", "B")

    assert result.correct is False
    assert result.score == Decimal("0")
    assert result.needs_manual_review is False


def test_single_empty_answer_is_incorrect() -> None:
    result = _judge(QuestionType.SINGLE, "A", "   ")

    assert result.correct is False
    assert result.score == Decimal("0")


# ---------------- 多选 ----------------


def test_multiple_order_does_not_matter() -> None:
    assert _judge(QuestionType.MULTIPLE, "A,B", "B,A").correct is True


def test_multiple_separators_do_not_matter() -> None:
    for submitted in ("AB", "A,B", "A、B", "b a", "A; B"):
        assert _judge(QuestionType.MULTIPLE, "A,B", submitted).correct is True, submitted


def test_multiple_duplicates_are_collapsed() -> None:
    assert _judge(QuestionType.MULTIPLE, "A,B", "A,A,B").correct is True


def test_multiple_missing_one_option_is_incorrect() -> None:
    result = _judge(QuestionType.MULTIPLE, "A,B,D", "A,B")

    assert result.correct is False
    assert result.score == Decimal("0")


def test_multiple_extra_option_is_incorrect() -> None:
    assert _judge(QuestionType.MULTIPLE, "A,B", "A,B,C").correct is False


# ---------------- 判断 ----------------


def test_judge_accepts_equivalent_tokens() -> None:
    for submitted in ("对", "正确", "是", "true", "T", "yes", "1", "√"):
        assert _judge(QuestionType.JUDGE, "对", submitted).correct is True, submitted
    for submitted in ("错", "错误", "否", "false", "F", "no", "0", "×"):
        assert _judge(QuestionType.JUDGE, "错", submitted).correct is True, submitted


def test_judge_opposite_answer_is_incorrect() -> None:
    result = _judge(QuestionType.JUDGE, "对", "错")

    assert result.correct is False
    assert result.score == Decimal("0")


def test_normalize_judge_answer_passthrough_for_unknown() -> None:
    assert normalize_judge_answer("maybe") == "maybe"
    assert normalize_judge_answer("  对 ") == "对"


# ---------------- 填空 ----------------


def test_blank_ignores_surrounding_whitespace() -> None:
    assert _judge(QuestionType.BLANK, "def", "  def  ").correct is True


def test_blank_collapses_inner_whitespace() -> None:
    assert _judge(QuestionType.BLANK, "hello world", "hello    world").correct is True


def test_blank_ignores_case() -> None:
    assert _judge(QuestionType.BLANK, "Def", "def").correct is True


def test_blank_mismatch_goes_to_manual_review_not_zero() -> None:
    """规划书 11.4：填空不一致是「转人工」，不是判 0。"""
    result = _judge(QuestionType.BLANK, "def", "function")

    assert result.needs_manual_review is True
    assert result.auto_scored is False
    assert result.correct is None
    assert result.score == Decimal("0")


def test_blank_match_is_auto_scored() -> None:
    result = _judge(QuestionType.BLANK, "def", "def")

    assert result.auto_scored is True
    assert result.correct is True
    assert result.score == Decimal("5")
    assert result.needs_manual_review is False


# ---------------- 代码 ----------------


def test_code_behaves_like_blank() -> None:
    matched = _judge(QuestionType.CODE, "print(1)", "print(1)")
    mismatched = _judge(QuestionType.CODE, "print(1)", "print(2)")

    assert matched.correct is True and matched.score == Decimal("5")
    assert mismatched.needs_manual_review is True
    assert mismatched.correct is None


# ---------------- 简答 ----------------


def test_essay_always_needs_manual_review() -> None:
    result = _judge(QuestionType.ESSAY, "参考答案", "我写的答案")

    assert result.auto_scored is False
    assert result.correct is None
    assert result.needs_manual_review is True
    assert result.score == Decimal("0")


def test_essay_keeps_reference_and_analysis() -> None:
    result = _judge(QuestionType.ESSAY, "参考答案", "作答")

    assert result.answer == "参考答案"
    assert result.analysis == "解析内容"


def test_empty_essay_scores_zero_without_manual_review() -> None:
    """未作答的简答不该进人工队列，否则待评判列表会被噪声淹没。"""
    result = _judge(QuestionType.ESSAY, "参考答案", "   ")

    assert result.score == Decimal("0")
    assert result.correct is False
    assert result.needs_manual_review is False


def test_empty_blank_scores_zero_without_manual_review() -> None:
    result = _judge(QuestionType.BLANK, "def", "")

    assert result.score == Decimal("0")
    assert result.needs_manual_review is False


# ---------------- 其它 ----------------


def test_score_is_preserved_on_match() -> None:
    result = _judge(QuestionType.SINGLE, "A", "A", score="12.5")

    assert result.score == Decimal("12.5")


def test_invalid_score_falls_back_to_zero() -> None:
    result = judge_answer(
        question_type=QuestionType.SINGLE,
        reference_answer="A",
        analysis=None,
        score=None,
        user_answer="A",
    )

    assert result.score == Decimal("0")
    assert result.correct is True


def test_empty_reference_answer_matches_empty_submission() -> None:
    # 客观题空作答直接判错，不会因为参考答案也为空而误判为对
    assert _judge(QuestionType.SINGLE, None, "").correct is False
