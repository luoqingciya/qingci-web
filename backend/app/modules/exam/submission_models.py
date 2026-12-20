"""考试模式相关的 ORM 模型（规划书 5.6 的答卷部分）。

三张表构成一次考试的数据链：

```
exams ──< exam_participants ──< exam_submissions ──< exam_answers >── exam_questions
              （名单）              （答卷）            （逐题作答）
```

约束要点：

- 同一场考试内 ``student_no`` 唯一（防重复名单）；
- 一名考生在同一场考试内**只有一条答卷**（规划书 11.10：单 token 单次提交，提交后锁定）；
- 同一答卷内 ``question_id`` 唯一（防重复作答记录）。
"""

from __future__ import annotations

from datetime import datetime
from decimal import Decimal
from enum import IntEnum

from sqlalchemy import (
    BigInteger,
    Boolean,
    DateTime,
    ForeignKey,
    Integer,
    Numeric,
    String,
    Text,
    UniqueConstraint,
)
from sqlalchemy.dialects.mysql import TINYINT
from sqlalchemy.orm import Mapped, mapped_column

from app.core.database import Base


class SubmissionStatus(IntEnum):
    """答卷状态（规划书 5.6：0 进行中 1 待评判 2 已完成）。"""

    IN_PROGRESS = 0
    PENDING_REVIEW = 1
    COMPLETED = 2


#: 答卷状态中文标签。统计、监控、报告三处都要用，集中定义避免各写一份后漂移。
SUBMISSION_STATUS_LABELS: dict[int, str] = {
    int(SubmissionStatus.IN_PROGRESS): "进行中",
    int(SubmissionStatus.PENDING_REVIEW): "待评判",
    int(SubmissionStatus.COMPLETED): "已完成",
}


class ExamParticipant(Base):
    """考生名单。"""

    __tablename__ = "exam_participants"
    __table_args__ = (
        UniqueConstraint("exam_id", "student_no", name="uq_exam_participants_exam_student"),
    )

    id: Mapped[int] = mapped_column(BigInteger, primary_key=True, autoincrement=True)
    exam_id: Mapped[int] = mapped_column(
        BigInteger, ForeignKey("exams.id", ondelete="CASCADE"), nullable=False, index=True
    )
    name: Mapped[str] = mapped_column(String(64), nullable=False)
    student_no: Mapped[str] = mapped_column(String(64), nullable=False)
    created_at: Mapped[datetime] = mapped_column(DateTime, nullable=False)


class ExamSubmission(Base):
    """一名考生的一次答卷。"""

    __tablename__ = "exam_submissions"
    __table_args__ = (
        UniqueConstraint("exam_id", "participant_id", name="uq_exam_submissions_exam_participant"),
    )

    id: Mapped[int] = mapped_column(BigInteger, primary_key=True, autoincrement=True)
    exam_id: Mapped[int] = mapped_column(
        BigInteger, ForeignKey("exams.id", ondelete="CASCADE"), nullable=False, index=True
    )
    participant_id: Mapped[int] = mapped_column(
        BigInteger,
        ForeignKey("exam_participants.id", ondelete="CASCADE"),
        nullable=False,
        index=True,
    )
    started_at: Mapped[datetime] = mapped_column(DateTime, nullable=False)
    submitted_at: Mapped[datetime | None] = mapped_column(DateTime)
    total_score: Mapped[Decimal] = mapped_column(
        Numeric(6, 2), nullable=False, default=Decimal("0")
    )
    status: Mapped[int] = mapped_column(
        TINYINT, nullable=False, default=SubmissionStatus.IN_PROGRESS, index=True
    )
    #: 进行中答卷的设备绑定摘要（SHA-256）；为空表示历史记录或管理员已重置，允许新设备绑定
    session_nonce: Mapped[str | None] = mapped_column(String(64))


class ExamAnswer(Base):
    """答卷中的一道题的作答与评分。"""

    __tablename__ = "exam_answers"
    __table_args__ = (
        UniqueConstraint(
            "submission_id", "question_id", name="uq_exam_answers_submission_question"
        ),
    )

    id: Mapped[int] = mapped_column(BigInteger, primary_key=True, autoincrement=True)
    submission_id: Mapped[int] = mapped_column(
        BigInteger,
        ForeignKey("exam_submissions.id", ondelete="CASCADE"),
        nullable=False,
        index=True,
    )
    question_id: Mapped[int] = mapped_column(
        BigInteger,
        ForeignKey("exam_questions.id", ondelete="CASCADE"),
        nullable=False,
        index=True,
    )
    revision: Mapped[int] = mapped_column(BigInteger, nullable=False, server_default="0")
    user_answer: Mapped[str | None] = mapped_column(Text)
    score: Mapped[Decimal] = mapped_column(Numeric(5, 2), nullable=False, default=Decimal("0"))
    auto_scored: Mapped[bool] = mapped_column(Boolean, nullable=False, default=False)
    needs_manual_review: Mapped[bool] = mapped_column(
        Boolean, nullable=False, default=False, index=True
    )
    reviewer_comment: Mapped[str | None] = mapped_column(Text)
    time_spent_sec: Mapped[int | None] = mapped_column(Integer)
