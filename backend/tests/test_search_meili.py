"""真实 Meilisearch 集成测试（默认跳过）。

假引擎只能验证「服务层逻辑对不对」，验证不了「引擎语义是不是我想的那样」——
分词、过滤语法、任务轮询、设置生效时机都必须在真引擎上跑一遍。

运行方式：

```bash
# 先起一个 Meilisearch（数据目录用临时目录即可）
./meilisearch --master-key test-only-index-key --db-path /tmp/meili-test --no-analytics

MEILI_TEST_URL=http://127.0.0.1:7700 MEILI_TEST_KEY=test-only-index-key \\
  .venv/Scripts/python.exe -m pytest tests/test_search_meili.py -v
```

**中文分词是这里最值得跑的一项**：Meilisearch 默认按空白与标点切词，
若中文按整句成词，「青瓷」就搜不到「青瓷与诗」。这条只能靠真引擎验证。
"""

from __future__ import annotations

import asyncio
import os
from collections.abc import AsyncIterator
from dataclasses import replace
from uuid import uuid4

import pytest

from app.modules.search import indexes
from app.modules.search.provider import MeilisearchProvider

URL = os.environ.get("MEILI_TEST_URL")
KEY = os.environ.get("MEILI_TEST_KEY")

pytestmark = pytest.mark.skipif(
    not URL, reason="未设置 MEILI_TEST_URL，跳过真实 Meilisearch 集成测试"
)


@pytest.fixture
async def provider(monkeypatch: pytest.MonkeyPatch) -> AsyncIterator[MeilisearchProvider]:
    """每例使用随机索引名，允许多个 worker 或多次测试共享同一临时引擎。"""
    from meilisearch_python_sdk import AsyncClient

    assert URL is not None
    prefix = f"qc_test_{uuid4().hex}_"
    isolated = {
        prefix + uid: replace(spec, uid=prefix + uid)
        for uid, spec in indexes.INDEX_SETTINGS.items()
    }
    monkeypatch.setattr(indexes, "INDEX_SETTINGS", isolated)
    for name in ("POSTS_INDEX", "QUESTIONS_INDEX", "SHARES_INDEX"):
        monkeypatch.setattr(indexes, name, prefix + getattr(indexes, name))

    client = MeilisearchProvider(URL, KEY)
    try:
        yield client
    finally:
        await client.aclose()
        # 没有创建索引的健康检查以及部分失败的用例也能安全清理。
        async with AsyncClient(URL, KEY) as sdk:
            await asyncio.gather(*(sdk.delete_index_if_exists(uid) for uid in isolated))


async def _completed(provider: MeilisearchProvider, task: int | None) -> None:
    assert task is not None
    result = await provider.wait(task, timeout_ms=10000)
    assert result["status"] == "succeeded", result


async def test_health(provider: MeilisearchProvider) -> None:
    assert await provider.health()


async def test_ensure_indexes_creates_all(provider: MeilisearchProvider) -> None:
    handled = await provider.ensure_indexes()

    assert set(handled) == set(indexes.INDEX_SETTINGS)


async def test_upsert_and_search_round_trip(provider: MeilisearchProvider) -> None:
    await provider.ensure_indexes()
    task = await provider.upsert(
        indexes.POSTS_INDEX,
        [
            {
                "id": "1",
                "title": "Meilisearch 入门",
                "summary": "全文检索",
                "content": "Meilisearch 是一个搜索引擎",
                "status": 1,
                "tags": ["搜索"],
                "published_ts": 1700000000,
            }
        ],
    )

    await _completed(provider, task)
    hits = await provider.search(indexes.POSTS_INDEX, "Meilisearch", limit=10)

    assert len(hits) == 1
    assert hits[0]["title"] == "Meilisearch 入门"


async def test_chinese_substring_search(provider: MeilisearchProvider) -> None:
    """中文按词切分后，部分关键词应能命中完整标题。

    这条是选择 Meilisearch 的关键前提：若中文只能整句匹配，
    搜索功能对中文站点基本没用。
    """
    await provider.ensure_indexes()
    task = await provider.upsert(
        indexes.POSTS_INDEX,
        [
            {
                "id": "1",
                "title": "青瓷与诗",
                "summary": "关于青瓷的随笔",
                "content": "青瓷是一种颜色，也是一种器物。",
                "status": 1,
                "tags": ["随笔"],
                "published_ts": 1700000000,
            }
        ],
    )

    await _completed(provider, task)
    hits = await provider.search(indexes.POSTS_INDEX, "青瓷", limit=10)

    assert len(hits) == 1, "中文分词后应能命中部分关键词"


async def test_filter_by_exam_id(provider: MeilisearchProvider) -> None:
    """题目按 exam_id 隔离依赖这条：过滤字段必须真的生效。"""
    await provider.ensure_indexes()
    task = await provider.upsert(
        indexes.QUESTIONS_INDEX,
        [
            {
                "id": "1",
                "exam_id": 7,
                "exam_title": "第一场",
                "stem": "Python 是什么",
                "type": 1,
                "type_label": "单选",
                "order_no": 1,
                "knowledge_tags": ["Python"],
                "options": [],
                "score": 5.0,
            },
            {
                "id": "2",
                "exam_id": 8,
                "exam_title": "第二场",
                "stem": "Python 的包管理器",
                "type": 1,
                "type_label": "单选",
                "order_no": 1,
                "knowledge_tags": ["Python"],
                "options": [],
                "score": 5.0,
            },
        ],
    )

    await _completed(provider, task)
    hits = await provider.search(indexes.QUESTIONS_INDEX, "Python", limit=10, filter="exam_id = 7")

    assert [hit["id"] for hit in hits] == ["1"]


async def test_delete_by_filter_only_removes_matching(provider: MeilisearchProvider) -> None:
    """整场重推题目时靠它清旧文档，删多了会误伤别的考试。"""
    await provider.ensure_indexes()
    task = await provider.upsert(
        indexes.QUESTIONS_INDEX,
        [
            {"id": "1", "exam_id": 7, "stem": "A", "type": 1, "order_no": 1},
            {"id": "2", "exam_id": 8, "stem": "B", "type": 1, "order_no": 1},
        ],
    )

    await _completed(provider, task)
    task = await provider.delete_by_filter(indexes.QUESTIONS_INDEX, "exam_id = 7")

    await _completed(provider, task)
    remaining = await provider.search(indexes.QUESTIONS_INDEX, "", limit=10)
    assert [hit["id"] for hit in remaining] == ["2"]


async def test_clear_empties_index(provider: MeilisearchProvider) -> None:
    await provider.ensure_indexes()
    task = await provider.upsert(indexes.POSTS_INDEX, [{"id": "1", "title": "x", "status": 1}])

    await _completed(provider, task)
    task = await provider.clear(indexes.POSTS_INDEX)

    await _completed(provider, task)
    assert await provider.search(indexes.POSTS_INDEX, "x", limit=10) == []


async def test_wait_reports_task_status(provider: MeilisearchProvider) -> None:
    """索引推送后要等任务落地，否则紧随其后的检索可能查不到。"""
    await provider.ensure_indexes()
    task_uid = await provider.upsert(
        indexes.POSTS_INDEX, [{"id": "1", "title": "任务", "status": 1}]
    )

    assert task_uid is not None
    result = await provider.wait(task_uid, timeout_ms=5000)

    assert result["status"] == "succeeded"


async def test_documents_are_searchable_right_after_wait(provider: MeilisearchProvider) -> None:
    """写入 → 等任务 → 立刻检索，必须能查到（验证 wait 的语义没理解错）。"""
    await provider.ensure_indexes()
    task_uid = await provider.upsert(
        indexes.POSTS_INDEX, [{"id": "1", "title": "立即可见", "status": 1}]
    )
    assert task_uid is not None
    await provider.wait(task_uid, timeout_ms=5000)

    hits = await provider.search(indexes.POSTS_INDEX, "立即可见", limit=10)

    assert len(hits) == 1


async def test_settings_are_effective_before_first_write(provider: MeilisearchProvider) -> None:
    """``ensure_indexes`` 内部必须等设置任务完成，否则首次带 filter 的写入会失败。

    这条验证的是「设置更新的任务也要等」这个容易漏掉的点。
    """
    await provider.ensure_indexes()

    # 设置刚更新完就能按 filterable 字段过滤，说明设置已生效
    hits = await provider.search(indexes.QUESTIONS_INDEX, "", limit=10, filter="exam_id = 999")
    assert hits == []
