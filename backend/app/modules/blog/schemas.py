"""博客模块请求 / 响应模型。

``status`` 沿用规划书 5.3 的数值语义：``0`` 草稿、``1`` 发布。前端用常量映射，
接口层不做字符串转换，保证与数据库语义一致。
"""

from __future__ import annotations

import re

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


class CategoryCreate(BaseModel):
    name: str = Field(min_length=1, max_length=64)
    slug: str | None = Field(default=None, max_length=64)

    @field_validator("slug")
    @classmethod
    def _validate_slug(cls, value: str | None) -> str | None:
        if value is None:
            return None
        normalized = normalize_slug(value)
        if not _SLUG_RE.match(normalized):
            raise ValueError("slug 只能由小写字母、数字与连字符组成")
        return normalized


class TagCreate(CategoryCreate):
    """标签与分类的字段完全一致。"""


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


class PostStatusUpdate(BaseModel):
    """发布 / 转草稿。``0`` 草稿，``1`` 发布。"""

    status: int = Field(ge=0, le=1)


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


class PostDetail(PostBrief):
    content: str = ""


class ArchiveYear(BaseModel):
    year: int
    total: int
