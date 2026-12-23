"""博客模块 ORM 模型（规划书 5.3）。

- ``posts.content`` 用 MySQL ``LONGTEXT``（Markdown 正文可能很长）；
- ``status`` 用 ``TINYINT``，取值见 :class:`PostStatus`；
- ``post_tags`` 是纯关联表，用 ``Table`` 而非模型类；
- 不使用 ORM relationship：全异步下隐式懒加载会抛 ``MissingGreenlet``，
  关联数据一律显式查询。
"""

from __future__ import annotations

from datetime import datetime
from enum import IntEnum

from sqlalchemy import BigInteger, Column, DateTime, ForeignKey, Index, String, Table
from sqlalchemy.dialects.mysql import LONGTEXT, TINYINT
from sqlalchemy.orm import Mapped, mapped_column

from app.core.database import Base


class PostStatus(IntEnum):
    """文章状态（规划书 5.3：0 草稿 1 发布）。"""

    DRAFT = 0
    PUBLISHED = 1


post_tags = Table(
    "post_tags",
    Base.metadata,
    Column(
        "post_id",
        BigInteger,
        ForeignKey("posts.id", ondelete="CASCADE"),
        primary_key=True,
    ),
    Column(
        "tag_id",
        BigInteger,
        ForeignKey("tags.id", ondelete="CASCADE"),
        primary_key=True,
    ),
)


class Post(Base):
    """博客文章。

    ``category_id`` 是对规划书 5.3 的补全：该节定义了 ``categories`` 表，§8.2/§8.3 也把
    「分类」列为组织维度，但没有给出 posts 与 categories 的关联字段。此处按常见博客语义
    采用「一篇文章属于一个分类」（可空，未分类时为 NULL），并在 docs/plan.md 附录 A 记录。
    """

    __tablename__ = "posts"
    __table_args__ = (
        # 公开侧查询一律是 status=已发布 + published_at 条件/排序（列表、归档、
        # 相邻文章、sitemap），复合索引让过滤与排序都走索引。
        Index("ix_posts_status_published_at", "status", "published_at"),
    )

    id: Mapped[int] = mapped_column(BigInteger, primary_key=True, autoincrement=True)
    title: Mapped[str] = mapped_column(String(255), nullable=False)
    slug: Mapped[str] = mapped_column(String(255), unique=True, nullable=False)
    summary: Mapped[str | None] = mapped_column(String(500))
    content: Mapped[str] = mapped_column(LONGTEXT, nullable=False)
    cover: Mapped[str | None] = mapped_column(String(255))
    category_id: Mapped[int | None] = mapped_column(
        BigInteger, ForeignKey("categories.id", ondelete="SET NULL"), index=True
    )
    status: Mapped[int] = mapped_column(TINYINT, nullable=False, default=PostStatus.DRAFT)
    published_at: Mapped[datetime | None] = mapped_column(DateTime)
    #: 阅读数：公开详情每次访问原子自增（草稿与后台预览不计数）
    views: Mapped[int] = mapped_column(BigInteger, nullable=False, default=0, server_default="0")
    created_at: Mapped[datetime] = mapped_column(DateTime, nullable=False)
    updated_at: Mapped[datetime] = mapped_column(DateTime, nullable=False)


class Category(Base):
    """文章分类。"""

    __tablename__ = "categories"

    id: Mapped[int] = mapped_column(BigInteger, primary_key=True, autoincrement=True)
    name: Mapped[str] = mapped_column(String(64), nullable=False)
    slug: Mapped[str] = mapped_column(String(64), unique=True, nullable=False)


class Tag(Base):
    """文章标签。"""

    __tablename__ = "tags"

    id: Mapped[int] = mapped_column(BigInteger, primary_key=True, autoincrement=True)
    name: Mapped[str] = mapped_column(String(64), nullable=False)
    slug: Mapped[str] = mapped_column(String(64), unique=True, nullable=False)


class PostRevision(Base):
    """保存修改前的内容，文章删除时一并清理。"""

    __tablename__ = "post_revisions"
    __table_args__ = (Index("ix_post_revisions_post_id_id", "post_id", "id"),)

    id: Mapped[int] = mapped_column(BigInteger, primary_key=True, autoincrement=True)
    post_id: Mapped[int] = mapped_column(BigInteger, ForeignKey("posts.id", ondelete="CASCADE"))
    title: Mapped[str] = mapped_column(String(255))
    snapshot: Mapped[str] = mapped_column(LONGTEXT)
    created_at: Mapped[datetime] = mapped_column(DateTime)
