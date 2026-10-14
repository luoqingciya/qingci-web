"""博客模块请求 / 响应模型。

``status`` 沿用规划书 5.3 的数值语义：``0`` 草稿、``1`` 发布。前端用常量映射，
接口层不做字符串转换，保证与数据库语义一致。
"""

from __future__ import annotations

import re
from datetime import datetime

from pydantic import BaseModel, Field, field_validator

SLUG_PATTERN = r"^[a-z0-9]+(?:-[a-z0-9]+)*$"
_SLUG_RE = re.compile(SLUG_PATTERN)


def normalize_slug(value: str) -> str:
    """小写化并去掉首尾空白，供校验与自动生成共用。"""
    return value.strip().lower()


class CategoryOut(BaseModel):
    id: int
    name: str
    slug: str


class TagOut(BaseModel):
    id: int
    name: str
    slug: str


def _normalize_optional_slug(value: str | None) -> str | None:
    """校验并归一化可选 slug（``None`` 表示「不指定」，交给后端生成）。"""
    if value is None:
        return None
    normalized = normalize_slug(value)
    if not _SLUG_RE.match(normalized):
        raise ValueError("slug 只能由小写字母、数字与连字符组成")
    return normalized


def _strip_name(value: str) -> str:
    """名称去首尾空格并保证非空（纯空格的名称没有意义）。"""
    stripped = value.strip()
    if not stripped:
        raise ValueError("名称不能为空")
    return stripped


class CategoryCreate(BaseModel):
    name: str = Field(min_length=1, max_length=64)
    slug: str | None = Field(default=None, max_length=64)

    @field_validator("name")
    @classmethod
    def _validate_name(cls, value: str) -> str:
        return _strip_name(value)

    @field_validator("slug")
    @classmethod
    def _validate_slug(cls, value: str | None) -> str | None:
        return _normalize_optional_slug(value)


class TagCreate(CategoryCreate):
    """标签与分类的字段完全一致。"""


class CategoryUpdate(BaseModel):
    """分类/标签的部分更新。

    两个字段都不传 → service 层抛「没有需要更新的字段」。
    ``slug`` 传 ``None`` 表示**不改**（而不是清空——slug 是 NOT NULL 且有唯一约束）。
    """

    name: str | None = Field(default=None, min_length=1, max_length=64)
    slug: str | None = Field(default=None, max_length=64)

    @field_validator("name")
    @classmethod
    def _validate_name(cls, value: str | None) -> str | None:
        return None if value is None else _strip_name(value)

    @field_validator("slug")
    @classmethod
    def _validate_slug(cls, value: str | None) -> str | None:
        return _normalize_optional_slug(value)


class TagUpdate(CategoryUpdate):
    """标签与分类的更新字段完全一致。"""


class TagMerge(BaseModel):
    """把本标签并入另一个标签，源标签随后被删除。"""

    target_id: int = Field(gt=0)


class PostCreate(BaseModel):
    title: str = Field(min_length=1, max_length=255)
    slug: str | None = Field(default=None, max_length=255)
    summary: str | None = Field(default=None, max_length=500)
    content: str = ""
    cover: str | None = Field(default=None, max_length=255)
    category_id: int | None = None
    tag_ids: list[int] = Field(default_factory=list)

    @field_validator("slug")
    @classmethod
    def _validate_slug(cls, value: str | None) -> str | None:
        if value is None:
            return None
        normalized = normalize_slug(value)
        if not _SLUG_RE.match(normalized):
            raise ValueError("slug 只能由小写字母、数字与连字符组成")
        return normalized


class PostUpdate(BaseModel):
    """部分更新。未传的字段保持不变；显式传 null 表示清空。"""

    title: str | None = Field(default=None, min_length=1, max_length=255)
    slug: str | None = Field(default=None, max_length=255)
    summary: str | None = Field(default=None, max_length=500)
    content: str | None = None
    cover: str | None = Field(default=None, max_length=255)
    category_id: int | None = None
    tag_ids: list[int] | None = None

    @field_validator("slug")
    @classmethod
    def _validate_slug(cls, value: str | None) -> str | None:
        if value is None:
            return None
        normalized = normalize_slug(value)
        if not _SLUG_RE.match(normalized):
            raise ValueError("slug 只能由小写字母、数字与连字符组成")
        return normalized


class PostFromShareRequest(PostCreate):
    """由一条分享转成博客草稿（规划书 9.7）。

    只使用 ``title`` / ``slug`` / ``category_id`` / ``tag_ids``；
    ``content`` 与 ``cover`` 由后端从分享内容生成，请求里传入的值会被忽略。
    """

    share_id: int = Field(gt=0)


class PostStatusUpdate(BaseModel):
    """发布 / 转草稿。``0`` 草稿，``1`` 发布。"""

    status: int = Field(ge=0, le=1)
    auto_share: bool = Field(
        default=False,
        description="首次发布时是否自动在分享域发一条动态（规划书 9.7）",
    )
    #: 可选：指定发布时间（ISO 8601）。设成**未来**即「定时发布」——到点自动对外
    #: 可见，不需要调度器（公开查询带 `published_at <= 现在` 条件）。
    published_at: datetime | None = None


class PostBrief(BaseModel):
    id: int
    title: str
    slug: str
    summary: str | None = None
    cover: str | None = None
    category: CategoryOut | None = None
    tags: list[TagOut] = Field(default_factory=list)
    status: int
    published_at: str | None = None
    created_at: str | None = None
    updated_at: str | None = None


class PostNeighbor(BaseModel):
    """相邻文章的跳转信息（上一篇 / 下一篇）。"""

    slug: str
    title: str


class PostDetail(PostBrief):
    content: str = ""
    #: 列表里**上面**那篇（更新的一篇）；已是最新时为 None
    prev: PostNeighbor | None = None
    #: 列表里**下面**那篇（更旧的一篇）；已是最旧时为 None
    next: PostNeighbor | None = None
    #: 相关文章（按共同标签数推荐），最多 3 条；没有共同标签时为空
    related: list[PostNeighbor] = Field(default_factory=list)


class ArchiveYear(BaseModel):
    year: int
    total: int
