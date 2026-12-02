"""搜索测试用的内存假引擎。

只实现服务层真正依赖的行为：按索引存文档、子串匹配、按 filter 过滤。

**刻意保持"笨"**：filter 只支持本模块用到的 `status = N` 与 `exam_id = N` 两种形式。
多支持一种语法就多一份「假引擎行为与真实引擎不一致」的假象，
真实 Meilisearch 的过滤能力由 ``test_search_meili.py`` 用真引擎验证。
"""

from __future__ import annotations

import re
from typing import Any

from app.modules.search.indexes import INDEX_SETTINGS

_FILTER = re.compile(r"^\s*(\w+)\s*=\s*(.+?)\s*$")


class FakeSearchProvider:
    """内存版搜索引擎。"""

    name = "fake"

    def __init__(self) -> None:
        self.documents: dict[str, dict[str, dict[str, Any]]] = {}
        #: 记录调用轨迹，用于断言「同步被触发了」
        self.calls: list[tuple[Any, ...]] = []
        #: 置为 True 后所有写入/检索都抛异常，用于验证降级
        self.broken = False
        self._task_uid = 0

    # ---- 内部 ----

    def _next_uid(self) -> int:
        self._task_uid += 1
        return self._task_uid

    def _guard(self) -> None:
        if self.broken:
            raise RuntimeError("引擎不可用")

    def ids(self, index: str) -> set[str]:
        return set(self.documents.get(index, {}))

    def get(self, index: str, document_id: str) -> dict[str, Any] | None:
        return self.documents.get(index, {}).get(document_id)

    # ---- SearchProvider ----

    async def health(self) -> dict[str, Any]:
        self._guard()
        return {"status": "available"}

    async def ensure_indexes(self) -> list[str]:
        self.calls.append(("ensure_indexes",))
        return list(INDEX_SETTINGS)

    async def upsert(self, index: str, documents: list[dict[str, Any]]) -> int | None:
        self.calls.append(("upsert", index, len(documents)))
        self._guard()
        if not documents:
            return None
        bucket = self.documents.setdefault(index, {})
        for document in documents:
            bucket[str(document["id"])] = dict(document)
        return self._next_uid()

    async def delete(self, index: str, document_ids: list[str]) -> int | None:
        self.calls.append(("delete", index, len(document_ids)))
        self._guard()
        bucket = self.documents.setdefault(index, {})
        for document_id in document_ids:
            bucket.pop(str(document_id), None)
        return self._next_uid()

    async def delete_by_filter(self, index: str, filter: str) -> int | None:
        self.calls.append(("delete_by_filter", index, filter))
        self._guard()
        bucket = self.documents.setdefault(index, {})
        doomed = [key for key, doc in bucket.items() if _passes(doc, filter)]
        for key in doomed:
            bucket.pop(key, None)
        return self._next_uid()

    async def clear(self, index: str) -> int | None:
        self.calls.append(("clear", index))
        self._guard()
        self.documents[index] = {}
        return self._next_uid()

    async def search_page(
        self,
        index: str,
        query: str,
        *,
        limit: int,
        offset: int = 0,
        filter: str | None = None,
    ) -> tuple[list[dict[str, Any]], int]:
        self.calls.append(("search", index, query))
        self._guard()
        matched = [
            document
            for document in self.documents.get(index, {}).values()
            if _matches(document, query) and _passes(document, filter)
        ]
        return matched[offset : offset + limit], len(matched)

    async def search(
        self, index: str, query: str, *, limit: int, filter: str | None = None
    ) -> list[dict[str, Any]]:
        hits, _ = await self.search_page(index, query, limit=limit, offset=0, filter=filter)
        return hits

    async def stats(self) -> dict[str, Any]:
        self._guard()
        return {
            "indexes": {
                uid: {"number_of_documents": len(self.documents.get(uid, {}))}
                for uid in INDEX_SETTINGS
            }
        }

    async def wait(self, task_uid: int, *, timeout_ms: int = 3000) -> dict[str, Any]:
        return {"uid": task_uid, "status": "succeeded", "error": None}


def _matches(document: dict[str, Any], query: str) -> bool:
    """子串匹配所有字符串字段与字符串列表。"""
    needle = query.casefold()
    if not needle:
        return True
    for key, value in document.items():
        if key.startswith("_") or key.endswith("_ts"):
            continue
        if isinstance(value, str) and needle in value.casefold():
            return True
        if isinstance(value, list) and any(needle in str(item).casefold() for item in value):
            return True
    return False


def _passes(document: dict[str, Any], filter: str | None) -> bool:
    if not filter:
        return True
    match = _FILTER.match(filter)
    if match is None:
        raise AssertionError(f"假引擎不支持这种 filter 语法：{filter}")
    field, raw = match.group(1), match.group(2)
    expected: Any = raw
    if raw.isdigit() or (raw.startswith("-") and raw[1:].isdigit()):
        expected = int(raw)
    return document.get(field) == expected
