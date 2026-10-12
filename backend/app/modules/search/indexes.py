"""索引定义与文档构造（规划书第十二章）。

三个索引：

| 索引 | 内容 | 检索字段 | 过滤字段 |
|---|---|---|---|
| ``posts`` | 博客文章 | title / summary / content / tags | status、category_id |
| ``questions`` | 考试题目（**按 exam_id 隔离**） | stem / knowledge_tags | exam_id、type |
| ``shares`` | 生活分享（默认不索引） | content | — |

两个必须守住的点：

1. **只索引已发布的文章**。草稿进了索引就等于把未完成的内容放到了公网搜索里。
2. **题目必须带 ``exam_id`` 且设为可过滤**。考试题目在开考前是保密的，
   搜索接口必须能把结果限定在某一场考试内（见 ``service.search`` 的 token 校验）。
"""

from __future__ import annotations

from dataclasses import dataclass
from datetime import UTC, datetime
from typing import Any

POSTS_INDEX = "posts"
QUESTIONS_INDEX = "questions"
SHARES_INDEX = "shares"


@dataclass(frozen=True, slots=True)
class IndexSpec:
    """一个索引的设置。"""

    uid: str
    searchable: tuple[str, ...]
    filterable: tuple[str, ...] = ()
    sortable: tuple[str, ...] = ()
    displayed: tuple[str, ...] = ()
    primary_key: str = "id"

    def settings(self) -> Any:
        """构造 SDK 的设置模型（延迟导入，未启用搜索时不必加载 SDK）。"""
        from meilisearch_python_sdk.models.settings import MeilisearchSettings

        return MeilisearchSettings(
            searchable_attributes=list(self.searchable),
            filterable_attributes=list(self.filterable),
            sortable_attributes=list(self.sortable),
            displayed_attributes=list(self.displayed) or None,
            # 中文没有空格分词，Meilisearch 默认按空格切会把整句当成一个词。
            # 这里不引入额外分词器（需要 Meilisearch 企业版或外部分词服务），
            # 但保留 typo_tolerance 默认值，至少能命中短词与标签。
            typo_tolerance=None,
        )


INDEX_SETTINGS: dict[str, IndexSpec] = {
    POSTS_INDEX: IndexSpec(
        uid=POSTS_INDEX,
        searchable=("title", "summary", "content", "tags"),
        filterable=("status", "category_id"),
        sortable=("published_ts", "created_ts"),
        displayed=(
            "id",
            "title",
            "slug",
            "summary",
            "cover",
            "tags",
            "category_name",
            "published_at",
            "published_ts",
        ),
    ),
    QUESTIONS_INDEX: IndexSpec(
        uid=QUESTIONS_INDEX,
        searchable=("stem", "knowledge_tags", "exam_title"),
        filterable=("exam_id", "type"),
        sortable=("order_no",),
        displayed=(
            "id",
            "exam_id",
            "exam_title",
            "order_no",
            "type",
            "type_label",
            "stem",
            "options",
            "score",
            "knowledge_tags",
        ),
    ),
    SHARES_INDEX: IndexSpec(
        uid=SHARES_INDEX,
        searchable=("content",),
        sortable=("created_ts",),
        displayed=("id", "content", "mood", "images", "created_at", "created_ts"),
    ),
}


def _timestamp(value: datetime | None) -> int:
    """转 Unix 秒。

    Meilisearch 的排序字段用数字最省事：DATETIME 存的是 naive UTC，
    直接转 ISO 字符串排序也能用，但数字不会有时区解释歧义。
    """
    if value is None:
        return 0
    aware = value if value.tzinfo else value.replace(tzinfo=UTC)
    return int(aware.timestamp())


def post_document(
    post: Any, *, tags: list[str] | None = None, category_name: str | None = None
) -> dict[str, Any]:
    """把一篇文章转成索引文档。"""
    return {
        "id": str(post.id),
        "title": post.title or "",
        "slug": post.slug or "",
        "summary": post.summary or "",
        "content": post.content or "",
        "cover": post.cover,
        "status": int(post.status),
        "category_id": int(post.category_id) if post.category_id is not None else 0,
        "category_name": category_name or "",
        "tags": list(tags or []),
        "published_at": post.published_at.isoformat() if post.published_at else None,
        "published_ts": _timestamp(post.published_at),
        "created_ts": _timestamp(post.created_at),
    }


def question_document(question: Any, *, exam_title: str) -> dict[str, Any]:
    """把一道题转成索引文档。``exam_id`` 必须带上，否则无法按考试隔离。"""
    from app.modules.exam.models import QUESTION_TYPE_LABELS

    return {
        "id": str(question.id),
        "exam_id": int(question.exam_id),
        "exam_title": exam_title,
        "order_no": int(question.order_no or 0),
        "type": int(question.type),
        "type_label": QUESTION_TYPE_LABELS.get(int(question.type), "未知"),
        "stem": question.stem or "",
        "options": list(question.options or []),
        "score": float(question.score or 0),
        "knowledge_tags": [str(tag) for tag in (question.knowledge_tags or [])],
    }


def share_document(share: Any) -> dict[str, Any]:
    """把一条动态转成索引文档（仅在 ``SEARCH_INDEX_SHARES`` 打开时使用）。"""
    return {
        "id": str(share.id),
        "content": share.content or "",
        "mood": share.mood,
        "images": list(share.images or []),
        "created_at": share.created_at.isoformat() if share.created_at else None,
        "created_ts": _timestamp(share.created_at),
    }
