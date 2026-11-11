"""错题本与艾宾浩斯复习（规划书十八章扩展方向，仅刷题模式记录）。

```
exam_questions ──< wrong_questions      （一道题 × 一个学习者 = 一条）

刷题模式是**匿名**的（无名单、无登录），错题的归属用 ``learner_key``：
浏览器本地随机生成的 UUID，作为**设备**身份而非人的身份——
解决「清缓存 / 换设备错题就丢」，又不收集任何个人信息。

艾宾浩斯队列：``stage`` 是复习阶段序号，``next_review_at`` 为空表示
已掌握（走完全部复习间隔）。
"""

from __future__ import annotations

from datetime import datetime

from sqlalchemy import (
    BigInteger,
    DateTime,
    ForeignKey,
    Index,
    Integer,
    String,
    UniqueConstraint,
)
from sqlalchemy.orm import Mapped, mapped_column

from app.core.database import Base


class WrongQuestion(Base):
    """错题本条目：一道题在某个学习者错题本里的当前复习状态。"""

    __tablename__ = "wrong_questions"

    id: Mapped[int] = mapped_column(BigInteger, primary_key=True, autoincrement=True)
    question_id: Mapped[int] = mapped_column(
        BigInteger,
        ForeignKey("exam_questions.id", ondelete="CASCADE"),
        # 考试被彻底删除时题目连带删除，错题条目跟着 CASCADE——
        # 快照式存储（把题干抄进本表）会让「考试删了错题还在」，
        # 但那样就要在本表再存一份答案，两处事实迟早不一致
    )
    learner_key: Mapped[str] = mapped_column(String(64))
    #: 累计答错次数
    wrong_count: Mapped[int] = mapped_column(Integer, nullable=False, default=1, server_default="1")
    #: 复习阶段（0 起步；答对推进，答错打回 0）
    stage: Mapped[int] = mapped_column(Integer, nullable=False, default=0, server_default="0")
    #: 下次应复习时间；**为空表示已掌握**
    next_review_at: Mapped[datetime | None] = mapped_column(DateTime)
    last_wrong_at: Mapped[datetime] = mapped_column(DateTime, nullable=False)
    last_correct_at: Mapped[datetime | None] = mapped_column(DateTime)
    created_at: Mapped[datetime] = mapped_column(DateTime, nullable=False)
    updated_at: Mapped[datetime] = mapped_column(DateTime, nullable=False)

    __table_args__ = (
        UniqueConstraint("question_id", "learner_key", name="uq_wrong_questions_question_learner"),
        # 错题本列表只按 learner_key 拉全量（单设备错题量级几百条），
        # 索引只为「错题本入口徽标数」这类只数 due 的轻查询留条路
        Index("ix_wrong_questions_learner", "learner_key"),
    )
