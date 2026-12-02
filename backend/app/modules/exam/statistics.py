"""统计计算（规划书 11.7）。

本模块是**纯函数**：输入是普通 dataclass，输出是可直接 JSON 序列化的 dict，
不接触数据库会话。这样统计口径能用单测钉死，数据库装配留在 service 层。

统计口径（务必与前端展示文案一致）：

- 只有**已提交**的答卷（``status != 进行中``）进入统计；仍在作答的不算。
- 待评判（``status == 待评判``）的答卷**计入**，但其主观题尚未评分，总分偏低，
  因此 summary 带 ``pending_review_count``，前端据此提示「暂定值」。
  排除它们反而会静默丢掉真实数据。
- 参考率 = 已提交答卷数 / 名单人数。
- 分数段分布按**得分率**分 5 档（＜60 / 60–69 / 70–79 / 80–89 / ≥90）。
  它与及格线**解耦**：及格线可自定义，分布不随它变。
- 标准差用**总体标准差**（除以 n），因为统计对象就是全班这个总体，不是抽样。
- 区分度 = 高分组得分率 − 低分组得分率，两组各取 27%（规划书 11.7）。
- 知识点掌握度里，一道多标签题的满分**在每个标签下都完整计入**。
  掌握度是比率，分子分母同口径，因此比率不受影响，只有绝对满分合计会重复计数。
"""

from __future__ import annotations

from dataclasses import dataclass
from datetime import datetime
from decimal import ROUND_CEILING, ROUND_HALF_UP, Decimal
from typing import Any

from app.core import accel
from app.core.utils import to_iso8601
from app.modules.exam.models import QUESTION_TYPE_LABELS

#: 满分中用于及格线的比例（考试未显式设置 ``pass_score`` 时使用）
DEFAULT_PASS_RATIO = Decimal("0.6")

#: 区分度的高低分组比例（规划书 11.7）
DISCRIMINATION_RATIO = Decimal("0.27")

#: 分数段（按得分率百分比，左闭右开；末段上界含 100）
SCORE_BANDS: tuple[tuple[str, Decimal, Decimal], ...] = (
    ("＜60%", Decimal("0"), Decimal("60")),
    ("60–69%", Decimal("60"), Decimal("70")),
    ("70–79%", Decimal("70"), Decimal("80")),
    ("80–89%", Decimal("80"), Decimal("90")),
    ("≥90%", Decimal("90"), Decimal("100")),
)

_CENT = Decimal("0.01")


# ---------------- 输入结构 ----------------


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


# ---------------- 基础统计 ----------------


def _round(value: Decimal) -> Decimal:
    """统一保留两位小数，避免不同路径产生不同的尾数。"""
    return value.quantize(_CENT, rounding=ROUND_HALF_UP)


def _as_decimal(value: Decimal | int | float | str) -> Decimal:
    return value if isinstance(value, Decimal) else Decimal(str(value))


def mean(values: list[Decimal]) -> Decimal | None:
    """算术平均。空列表返回 ``None``（而不是 0，0 会被误读为「全是零分」）。"""
    if not values:
        return None
    total = sum((_as_decimal(item) for item in values), Decimal("0"))
    return _round(total / len(values))


def median(values: list[Decimal]) -> Decimal | None:
    """中位数。偶数个取中间两个的平均。"""
    if not values:
        return None
    ordered = sorted(_as_decimal(item) for item in values)
    middle = len(ordered) // 2
    if len(ordered) % 2 == 1:
        return _round(ordered[middle])
    return _round((ordered[middle - 1] + ordered[middle]) / 2)


def population_std(values: list[Decimal]) -> Decimal | None:
    """总体标准差（除以 n）。

    只有 1 个样本时无意义，返回 ``None``；不返回 0，否则前端会显示「毫无波动」。
    """
    if len(values) < 2:
        return None
    average = mean(values)
    if average is None:  # pragma: no cover - len >= 2 时不可能
        return None
    variance = sum(((_as_decimal(item) - average) ** 2 for item in values), Decimal("0")) / len(
        values
    )
    return _round(variance.sqrt())


def rate(numerator: int | Decimal, denominator: int | Decimal) -> Decimal | None:
    """百分比（0–100，两位小数）。分母为 0 返回 ``None``。"""
    denominator = _as_decimal(denominator)
    if denominator == 0:
        return None
    return _round(_as_decimal(numerator) / denominator * Decimal("100"))


def resolve_pass_score(exam_pass_score: Decimal | None, max_score: Decimal) -> Decimal:
    """确定及格线：考试显式设置优先，否则取满分的 60%。

    规划书 11.7 要求给出及格率，但没定义及格线来自哪里，因此补一个可配置字段，
    并以 60% 作为缺省——这是国内考试的通行约定。
    """
    if exam_pass_score is not None:
        return _round(_as_decimal(exam_pass_score))
    if max_score <= 0:
        return Decimal("0.00")
    return _round(max_score * DEFAULT_PASS_RATIO)


def score_distribution(scores: list[Decimal], max_score: Decimal) -> list[dict[str, Any]]:
    """分数段分布。``max_score`` 为 0 时全部归入首段，不抛错。"""
    buckets = [0] * len(SCORE_BANDS)
    for score in scores:
        index = _band_index(score, max_score)
        buckets[index] += 1
    return [
        {"label": label, "low": float(low), "high": float(high), "count": buckets[index]}
        for index, (label, low, high) in enumerate(SCORE_BANDS)
    ]


def _band_index(score: Decimal, max_score: Decimal) -> int:
    if max_score <= 0:
        return 0
    percent = _as_decimal(score) / _as_decimal(max_score) * Decimal("100")
    for index, (_, low, high) in enumerate(SCORE_BANDS):
        is_last = index == len(SCORE_BANDS) - 1
        if low <= percent < high or (is_last and percent >= high):
            return index
    # percent 为负（理论上不会出现，分数不会低于 0）
    return 0


def discrimination_group_size(count: int, ratio: Decimal = DISCRIMINATION_RATIO) -> int:
    """高低分组各取多少人。

    取 ``ceil(n × 27%)``；若两组会重叠（人数太少），退化为各取一半；
    ``n < 2`` 时无法分组，返回 0。
    """
    if count < 2:
        return 0
    size = int((_as_decimal(count) * ratio).to_integral_value(rounding=ROUND_CEILING))
    size = max(1, size)
    if size * 2 > count:
        size = count // 2
    return max(0, size)


# ---------------- 装配 ----------------


def _max_score(questions: list[QuestionInfo]) -> Decimal:
    return sum((_as_decimal(item.score) for item in questions), Decimal("0"))


def _answer_map(submission: SubmissionInfo) -> dict[int, AnswerInfo]:
    return {item.question_id: item for item in submission.answers}


def _answer_maps(submissions: list[SubmissionInfo]) -> dict[int, dict[int, AnswerInfo]]:
    """一次性把所有答卷的作答建成查找表。

    逐题统计是「题 × 卷」的双重循环，若在循环内反复调用 ``_answer_map``，
    100 题 × 50 卷会把同一份答卷的 dict 重建 100 次。这里每份卷只建一次。
    """
    return {item.submission_id: _answer_map(item) for item in submissions}


def build_exam_statistics(
    questions: list[QuestionInfo],
    submissions: list[SubmissionInfo],
    *,
    participant_count: int,
    exam_pass_score: Decimal | None = None,
) -> dict[str, Any]:
    """单场考试统计（规划书 11.7）。

    ``submissions`` 必须只包含**已提交**的答卷；``participant_count`` 是名单人数，
    用于算参考率（名单里没来的人也要计入分母，否则参考率恒为 100%）。
    """
    max_score = _max_score(questions)
    scores = [_as_decimal(item.total_score) for item in submissions]
    pass_score = resolve_pass_score(exam_pass_score, max_score)

    submitted = len(submissions)
    pending_review = sum(1 for item in submissions if item.status == 1)

    rust_summary = accel.compute_score_summary(scores, max_score, pass_score)
    if rust_summary is not None:
        passed, avg_dec, med_dec, std_dec, hi_dec, lo_dec, buckets = rust_summary
        dist = [
            {"label": label, "low": float(low), "high": float(high), "count": buckets[index]}
            for index, (label, low, high) in enumerate(SCORE_BANDS)
        ]
    else:
        passed = sum(1 for item in scores if item >= pass_score)
        avg_dec = mean(scores)
        med_dec = median(scores)
        std_dec = population_std(scores)
        hi_dec = max(scores) if scores else None
        lo_dec = min(scores) if scores else None
        dist = score_distribution(scores, max_score)

    summary = {
        "participant_count": participant_count,
        "submitted_count": submitted,
        "pending_review_count": pending_review,
        "participation_rate": _opt_float(rate(submitted, participant_count)),
        "max_score": float(max_score),
        "pass_score": float(pass_score),
        "pass_rate": _opt_float(rate(passed, submitted)),
        "passed_count": passed,
        "avg_score": _opt_float(avg_dec),
        "median_score": _opt_float(med_dec),
        "std_score": _opt_float(std_dec),
        "highest_score": _opt_float(hi_dec),
        "lowest_score": _opt_float(lo_dec),
        "score_distribution": dist,
    }
    return {
        "summary": summary,
        "questions": _build_question_statistics(questions, submissions),
        "knowledge": knowledge_mastery(questions, submissions),
    }


def _build_question_statistics(
    questions: list[QuestionInfo], submissions: list[SubmissionInfo]
) -> list[dict[str, Any]]:
    """逐题统计：作答人数、正确人数、正确率、平均得分率、区分度。"""
    total = len(submissions)
    # 总分降序决定高低分组；并列时按 submission_id 兜底，保证结果可复现
    order = sorted(
        range(total),
        key=lambda index: (submissions[index].total_score, submissions[index].submission_id),
        reverse=True,
    )
    group_size = discrimination_group_size(total)
    high_group = order[:group_size]
    low_group = order[total - group_size :] if group_size else []

    answer_maps = _answer_maps(submissions)
    rows: list[dict[str, Any]] = []
    for question in questions:
        full = _as_decimal(question.score)
        answered = 0
        correct = 0
        earned = Decimal("0")
        for submission in submissions:
            answer = answer_maps[submission.submission_id].get(question.id)
            if answer is None:
                continue
            if answer.answered:
                answered += 1
            if full > 0 and _as_decimal(answer.score) >= full:
                correct += 1
            earned += _as_decimal(answer.score)

        rows.append(
            {
                "question_id": question.id,
                "order_no": question.order_no,
                "type": question.type,
                "type_label": QUESTION_TYPE_LABELS.get(int(question.type), "未知"),
                "score": float(full),
                "knowledge_tags": list(question.knowledge_tags),
                "answered_count": answered,
                "correct_count": correct,
                # 分母是「已提交答卷数」：漏答也算没答对，才反映全班掌握程度
                "correct_rate": _opt_float(rate(correct, total)),
                "avg_score": _opt_float(earned / total if total else None),
                "avg_score_rate": _opt_float(rate(earned, full * total) if total else None),
                "discrimination": _opt_float(
                    _discrimination(question, submissions, high_group, low_group, full, answer_maps)
                ),
            }
        )
    return rows


def _discrimination(
    question: QuestionInfo,
    submissions: list[SubmissionInfo],
    high_group: list[int],
    low_group: list[int],
    full: Decimal,
    answer_maps: dict[int, dict[int, AnswerInfo]],
) -> Decimal | None:
    """区分度 = 高分组得分率 − 低分组得分率（规划书 11.7）。

    两组人数相同，所以直接比较得分率；满分 0 的题目无意义，返回 ``None``。
    """
    if not high_group or not low_group or full <= 0:
        return None

    def group_rate(indices: list[int]) -> Decimal:
        earned = Decimal("0")
        for index in indices:
            answer = answer_maps[submissions[index].submission_id].get(question.id)
            if answer is not None:
                earned += _as_decimal(answer.score)
        return earned / (full * len(indices))

    return _round((group_rate(high_group) - group_rate(low_group)) * Decimal("100"))


def knowledge_mastery(
    questions: list[QuestionInfo], submissions: list[SubmissionInfo]
) -> list[dict[str, Any]]:
    """按知识点聚合的掌握度（规划书 11.7）。

    同一道题带多个标签时，它的满分与得分在**每个标签下都完整计入**，
    因此这是「掌握度视图」而不是分数预算，各标签的满分合计会大于卷面总分。
    """
    total = len(submissions)
    buckets: dict[str, dict[str, Any]] = {}
    answer_maps = _answer_maps(submissions)
    for question in questions:
        full = _as_decimal(question.score)
        earned = Decimal("0")
        answered = 0
        for submission in submissions:
            answer = answer_maps[submission.submission_id].get(question.id)
            if answer is None:
                continue
            earned += _as_decimal(answer.score)
            if answer.answered:
                answered += 1
        for tag in question.knowledge_tags:
            bucket = buckets.setdefault(
                tag,
                {
                    "tag": tag,
                    "question_count": 0,
                    "answered_count": 0,
                    "max_score": Decimal("0"),
                    "earned": Decimal("0"),
                },
            )
            bucket["question_count"] += 1
            bucket["max_score"] += full * total
            bucket["earned"] += earned
            bucket["answered_count"] += answered

    rows = [
        {
            "tag": bucket["tag"],
            "question_count": bucket["question_count"],
            "answered_count": bucket["answered_count"],
            "max_score": float(bucket["max_score"]),
            "earned": float(bucket["earned"]),
            "mastery": _opt_float(rate(bucket["earned"], bucket["max_score"])),
        }
        for bucket in buckets.values()
    ]
    # 掌握度升序：最薄弱的排在前面，方便直接补课
    rows.sort(key=lambda item: (item["mastery"] is None, item["mastery"] or 0))
    return rows


def build_student_report(
    questions: list[QuestionInfo],
    submissions: list[SubmissionInfo],
    submission_id: int,
) -> dict[str, Any]:
    """单考生分析（规划书 11.7）：排名、百分位、逐题明细、知识点雷达。

    ``submissions`` 需包含该生在内的**全部已提交答卷**，否则排名与百分位无从计算。
    """
    target = next((item for item in submissions if item.submission_id == submission_id), None)
    if target is None:
        return {}

    placement = rank_submissions(submissions).get(submission_id, {})

    answers = _answer_map(target)
    details: list[dict[str, Any]] = []
    for question in questions:
        answer = answers.get(question.id)
        details.append(
            {
                "question_id": question.id,
                "order_no": question.order_no,
                "type": question.type,
                "score": float(_as_decimal(question.score)),
                "knowledge_tags": list(question.knowledge_tags),
                "answered": bool(answer.answered) if answer else False,
                "earned": float(_as_decimal(answer.score)) if answer else 0.0,
                "time_spent_sec": answer.time_spent_sec if answer else None,
            }
        )

    max_score = float(_max_score(questions))
    distribution = _score_distribution(submissions, target, max_score)

    return {
        "submission_id": target.submission_id,
        "participant_id": target.participant_id,
        "student_no": target.student_no,
        "name": target.name,
        "status": target.status,
        "total_score": float(_as_decimal(target.total_score)),
        "max_score": max_score,
        "rank": placement.get("rank", 1),
        "total_students": placement.get("total_students", len(submissions)),
        "percentile": placement.get("percentile"),
        "submitted_at": to_iso8601(target.submitted_at),
        "answers": details,
        "knowledge": _student_knowledge(questions, answers),
        "time_spent_sec": sum(item.time_spent_sec or 0 for item in target.answers),
        # 班级得分段分布（报告 PDF 的图表版用）：mine 标记本人所在分段
        "distribution": distribution,
    }


def _score_distribution(
    submissions: list[SubmissionInfo], target: SubmissionInfo, max_score: float
) -> list[dict[str, Any]]:
    """全班得分率分档计数（复用统计页的 ``score_distribution``）。

    ``mine`` 标记考生本人所在档，报告 PDF 据此高亮并提示。
    满分为 0（全部题目没配分）时分布无意义，返回空列表让报告跳过图表。
    """
    if max_score <= 0:
        return []

    target_decimal = _as_decimal(target.total_score)
    mine_index = _band_index(target_decimal, _as_decimal(max_score))
    bands = score_distribution(
        [_as_decimal(item.total_score) for item in submissions],
        _as_decimal(max_score),
    )
    return [
        {"segment": band["label"], "count": band["count"], "mine": index == mine_index}
        for index, band in enumerate(bands)
        if band["count"] or index == mine_index
    ]


def rank_submissions(submissions: list[SubmissionInfo]) -> dict[int, dict[str, Any]]:
    """按总分给全部答卷排名并算出各自百分位。

    一次算全场，供单考生报告、统计页与导出复用（否则每个考生各跑一遍是 O(N²)）。

    并列名次按 1,2,2,4 规则；百分位 = 成绩**严格低于**本人的人数 / 总人数 × 100，
    因此并列者百分位相同。只有 1 份答卷时百分位无意义，返回 ``None``。
    """
    total = len(submissions)
    if total == 0:
        return {}

    counts: dict[Decimal, int] = {}
    for item in submissions:
        score = _as_decimal(item.total_score)
        counts[score] = counts.get(score, 0) + 1

    # 从高到低累计，一次得到每个分数的名次与「严格低于它的人数」
    rank_of: dict[Decimal, int] = {}
    below_of: dict[Decimal, int] = {}
    seen = 0
    for score in sorted(counts, reverse=True):
        rank_of[score] = seen + 1
        below_of[score] = total - seen - counts[score]
        seen += counts[score]

    result: dict[int, dict[str, Any]] = {}
    for item in submissions:
        score = _as_decimal(item.total_score)
        result[item.submission_id] = {
            "rank": rank_of[score],
            "percentile": _opt_float(rate(below_of[score], total)) if total >= 2 else None,
            "total_students": total,
        }
    return result


def _student_knowledge(
    questions: list[QuestionInfo], answers: dict[int, AnswerInfo]
) -> list[dict[str, Any]]:
    """单考生的知识点掌握度（雷达图数据）。"""
    buckets: dict[str, dict[str, Any]] = {}
    for question in questions:
        full = _as_decimal(question.score)
        answer = answers.get(question.id)
        earned = _as_decimal(answer.score) if answer else Decimal("0")
        for tag in question.knowledge_tags:
            bucket = buckets.setdefault(
                tag, {"tag": tag, "max_score": Decimal("0"), "earned": Decimal("0")}
            )
            bucket["max_score"] += full
            bucket["earned"] += earned

    rows = [
        {
            "tag": bucket["tag"],
            "max_score": float(bucket["max_score"]),
            "earned": float(bucket["earned"]),
            "mastery": _opt_float(rate(bucket["earned"], bucket["max_score"])),
        }
        for bucket in buckets.values()
    ]
    rows.sort(key=lambda item: (item["mastery"] is None, item["mastery"] or 0))
    return rows


def _opt_float(value: Decimal | None) -> float | None:
    """``None`` 原样透出，供前端区分「0 分」与「无数据」。"""
    return None if value is None else float(_round(value))
