"""考试模块 ORM 模型（规划书 5.6）。

- ``exams``：一场考试/刷题，``token`` 是考生访问入口；
- ``exam_questions``：题目**直接属于某场考试**，不设独立题库（规划书 11.2），
  因此不同考试的同名题目相互独立。

``deleted_at`` 为软删除（规划书 11.9），列表默认过滤掉已删除的记录。
"""

from __future__ import annotations

from datetime import datetime
from decimal import Decimal
from enum import IntEnum
from typing import Any

from sqlalchemy import (
    JSON,
    BigInteger,
    Boolean,
    DateTime,
    ForeignKey,
    Integer,
    Numeric,
    String,
    Text,
)
from sqlalchemy.dialects.mysql import TINYINT
from sqlalchemy.orm import Mapped, mapped_column

from app.core.database import Base


class ExamMode(IntEnum):
    """考试模式（规划书 5.6：1 刷题 2 考试）。"""

    PRACTICE = 1
    EXAM = 2


class ExamStatus(IntEnum):
    """考试状态（规划书 5.6：0 未发布 1 进行中 2 已结束）。"""

    UNPUBLISHED = 0
    RUNNING = 1
    FINISHED = 2


class QuestionType(IntEnum):
    """题型（规划书 5.6）。"""

    SINGLE = 1  # 单选
    MULTIPLE = 2  # 多选
    JUDGE = 3  # 判断
    BLANK = 4  # 填空
    CODE = 5  # 代码
    ESSAY = 6  # 简答


#: 需要程序精确比对的题型（规划书 11.4：单选/多选/判断/填空/代码）
EXACT_MATCH_TYPES = frozenset(
    {
        QuestionType.SINGLE,
        QuestionType.MULTIPLE,
        QuestionType.JUDGE,
        QuestionType.BLANK,
        QuestionType.CODE,
    }
)

#: 比对后直接判对错（不给部分分）的客观题
CHOICE_TYPES = frozenset({QuestionType.SINGLE, QuestionType.MULTIPLE, QuestionType.JUDGE})

#: 一律转人工评判的题型（规划书 11.4：简答）
ALWAYS_MANUAL_TYPES = frozenset({QuestionType.ESSAY})

QUESTION_TYPE_LABELS: dict[int, str] = {
    QuestionType.SINGLE: "单选",
    QuestionType.MULTIPLE: "多选",
    QuestionType.JUDGE: "判断",
    QuestionType.BLANK: "填空",
    QuestionType.CODE: "代码",
    QuestionType.ESSAY: "简答",
}


class Exam(Base):
    """一场考试或刷题。"""

    __tablename__ = "exams"

    id: Mapped[int] = mapped_column(BigInteger, primary_key=True, autoincrement=True)
    title: Mapped[str] = mapped_column(String(255), nullable=False)
    token: Mapped[str] = mapped_column(String(32), unique=True, nullable=False)
    mode: Mapped[int] = mapped_column(TINYINT, nullable=False, default=ExamMode.PRACTICE)
    # 刷题模式无时限，故可空
    duration_min: Mapped[int | None] = mapped_column(Integer)
    start_at: Mapped[datetime | None] = mapped_column(DateTime)
    end_at: Mapped[datetime | None] = mapped_column(DateTime)
    status: Mapped[int] = mapped_column(TINYINT, nullable=False, default=ExamStatus.UNPUBLISHED)
    # 及格线（规划书 11.7 的「及格率」需要它）。留空时按满分 60% 计算，
    # 见 ``app.modules.exam.statistics.resolve_pass_score``。
    pass_score: Mapped[Decimal | None] = mapped_column(Numeric(6, 2))
    archived: Mapped[bool] = mapped_column(Boolean, nullable=False, default=False)
    archived_at: Mapped[datetime | None] = mapped_column(DateTime)
    deleted_at: Mapped[datetime | None] = mapped_column(DateTime)
    created_at: Mapped[datetime] = mapped_column(DateTime, nullable=False)


class ExamQuestion(Base):
    """某场考试下的一道题目。"""

    __tablename__ = "exam_questions"

    id: Mapped[int] = mapped_column(BigInteger, primary_key=True, autoincrement=True)
    exam_id: Mapped[int] = mapped_column(
        BigInteger, ForeignKey("exams.id", ondelete="CASCADE"), nullable=False, index=True
    )
    order_no: Mapped[int] = mapped_column(Integer, nullable=False, default=0)
    type: Mapped[int] = mapped_column(TINYINT, nullable=False)
    stem: Mapped[str] = mapped_column(Text, nullable=False)
    # 选项：``[{"key": "A", "text": "..."}, ...]``，判断题可为空
    options: Mapped[list[Any] | None] = mapped_column(JSON)
    answer: Mapped[str | None] = mapped_column(Text)
    analysis: Mapped[str | None] = mapped_column(Text)
    knowledge_tags: Mapped[list[Any] | None] = mapped_column(JSON)
    score: Mapped[Decimal] = mapped_column(Numeric(5, 2), nullable=False, default=Decimal("0"))
    created_at: Mapped[datetime] = mapped_column(DateTime, nullable=False)
