"""Meilisearch provider 的请求契约测试（**不需要真实引擎**）。

使用**本地录制服务器**：它按 Meilisearch 的 HTTP 协议回应，
并记录我们发出的每一个请求。

这能验证两件事：

1. 我们发出去的请求**形状**对不对（路径、方法、请求体字段名）；
2. 我们**解析**引擎响应的方式对不对（字段名、任务状态）。

它**验证不了**「引擎的行为是否如文档所述」——中文分词、过滤语义、任务时序
必须在真机上跑 ``test_search_meili.py``。这两层是互补的，不能互相替代。
"""

from __future__ import annotations

import json
import threading
from collections.abc import AsyncIterator, Iterator
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from typing import Any
from urllib.parse import urlparse

import pytest

from app.modules.search import indexes
from app.modules.search.provider import MeilisearchProvider


class _Recorder:
    """记录请求并生成 Meilisearch 风格响应。"""

    def __init__(self, url: str) -> None:
        self.url = url
        self.requests: list[dict[str, Any]] = []
        self.indexes: set[str] = set()
        self.task_uid = 0

    @staticmethod
    def _index_body(uid: str) -> dict[str, Any]:
        """索引详情。SDK 会读 createdAt / updatedAt，缺了直接 KeyError。"""
        return {
            "uid": uid,
            "primaryKey": "id",
            "createdAt": "2026-10-12T00:00:00Z",
            "updatedAt": "2026-10-12T00:00:00Z",
        }

    def next_task(self) -> dict[str, Any]:
        self.task_uid += 1
        return {
            "taskUid": self.task_uid,
            "indexUid": None,
            "status": "enqueued",
            "type": "documentAdditionOrUpdate",
            "enqueuedAt": "2026-10-12T00:00:00Z",
        }

    def handle(self, method: str, path: str, body: Any) -> tuple[int, dict[str, Any]]:
        self.requests.append({"method": method, "path": path, "body": body})

        if path == "/health":
            return 200, {"status": "available"}

        if path == "/stats":
            return 200, {
                "databaseSize": 1024,
                "lastUpdate": "2026-10-12T00:00:00Z",
                "indexes": {
                    uid: {
                        "numberOfDocuments": 3,
                        "isIndexing": False,
                        # SDK 的 ClientStats 把 fieldDistribution 标为必填
                        "fieldDistribution": {},
                    }
                    for uid in sorted(self.indexes)
                },
            }

        if path.startswith("/tasks/"):
            return 200, {
                "uid": int(path.rsplit("/", 1)[-1]),
                "indexUid": None,
                "status": "succeeded",
                "type": "documentAdditionOrUpdate",
                "enqueuedAt": "2026-10-12T00:00:00Z",
            }

        if path == "/indexes" and method == "GET":
            return 200, {
                "results": [self._index_body(uid) for uid in sorted(self.indexes)],
                "offset": 0,
                "limit": 20,
                "total": len(self.indexes),
            }

        if path == "/indexes" and method == "POST":
            uid = (body or {}).get("uid", "")
            self.indexes.add(uid)
            return 202, self.next_task()

        if path.startswith("/indexes/"):
            rest = path[len("/indexes/") :]
            uid, _, suffix = rest.partition("/")
            if not suffix and method == "GET":
                if uid in self.indexes:
                    return 200, self._index_body(uid)
                return 404, {"message": "index not found", "code": "index_not_found"}
            if suffix == "settings" and method in ("PATCH", "PUT"):
                self.indexes.add(uid)
                return 202, self.next_task()
            if suffix == "search" and method == "POST":
                return 200, {
                    "hits": [
                        {
                            "id": "1",
                            "title": "命中标题",
                            "_formatted": {"title": "<em>命中</em>标题"},
                        }
                    ],
                    "query": (body or {}).get("q", ""),
                    "processingTimeMs": 1,
                    "limit": (body or {}).get("limit", 20),
                    "offset": (body or {}).get("offset", 0),
                    "estimatedTotalHits": 42,
                }
            if suffix.startswith("documents") and method in ("POST", "PUT", "DELETE"):
                self.indexes.add(uid)
                return 202, self.next_task()

        return 200, {}


class _Handler(BaseHTTPRequestHandler):
    recorder: _Recorder

    def _dispatch(self, method: str) -> None:
        length = int(self.headers.get("Content-Length") or 0)
        raw = self.rfile.read(length) if length else b""
        body: Any = None
        if raw:
            try:
                body = json.loads(raw)
            except json.JSONDecodeError:
                body = raw.decode("utf-8", "replace")

        path = urlparse(self.path).path
        status, payload = self.recorder.handle(method, path, body)
        data = json.dumps(payload).encode("utf-8")
        self.send_response(status)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def do_GET(self) -> None:
        self._dispatch("GET")

    def do_POST(self) -> None:
        self._dispatch("POST")

    def do_PUT(self) -> None:
        self._dispatch("PUT")

    def do_PATCH(self) -> None:
        self._dispatch("PATCH")

    def do_DELETE(self) -> None:
        self._dispatch("DELETE")

    def log_message(self, *args: Any) -> None:
        """静音，避免污染测试输出。"""


@pytest.fixture(scope="module")
def recording_server() -> Iterator[ThreadingHTTPServer]:
    """每个 worker 复用本地监听端口，避免每例关闭时等待默认的 0.5 秒轮询。"""
    with ThreadingHTTPServer(("127.0.0.1", 0), _Handler) as server:
        thread = threading.Thread(
            target=server.serve_forever, kwargs={"poll_interval": 0.01}, daemon=True
        )
        thread.start()
        try:
            yield server
        finally:
            server.shutdown()
            thread.join()


@pytest.fixture
def recorder(recording_server: ThreadingHTTPServer) -> _Recorder:
    """请求记录、模拟索引和任务序号只属于本用例。"""
    state = _Recorder(f"http://127.0.0.1:{recording_server.server_port}")

    class Handler(_Handler):
        recorder = state

    recording_server.RequestHandlerClass = Handler
    return state


@pytest.fixture
async def provider(recorder: _Recorder) -> AsyncIterator[MeilisearchProvider]:
    client = MeilisearchProvider(recorder.url, "test-key", timeout=5)
    try:
        yield client
    finally:
        await client.aclose()


def _find(recorder: Any, *, method: str, needle: str) -> dict[str, Any] | None:
    for item in recorder.requests:
        if item["method"] == method and needle in item["path"]:
            return item
    return None


# ---------------- 索引设置 ----------------


async def test_ensure_indexes_sends_settings_for_every_index(
    provider: MeilisearchProvider, recorder: Any
) -> None:
    handled = await provider.ensure_indexes()

    assert set(handled) == set(indexes.INDEX_SETTINGS)
    for uid in indexes.INDEX_SETTINGS:
        request = _find(recorder, method="PATCH", needle=f"/indexes/{uid}/settings")
        if request is None:
            request = _find(recorder, method="PUT", needle=f"/indexes/{uid}/settings")
        assert request is not None, f"{uid} 没有下发设置"
        body = request["body"]
        assert "searchableAttributes" in body
        assert "filterableAttributes" in body
        assert body["searchableAttributes"] == list(indexes.INDEX_SETTINGS[uid].searchable)


async def test_question_index_declares_exam_id_filterable(
    provider: MeilisearchProvider, recorder: Any
) -> None:
    """题目隔离全靠这个过滤字段，漏了就白做。"""
    await provider.ensure_indexes()

    request = _find(
        recorder, method="PATCH", needle=f"/indexes/{indexes.QUESTIONS_INDEX}/settings"
    ) or _find(recorder, method="PUT", needle=f"/indexes/{indexes.QUESTIONS_INDEX}/settings")

    assert request is not None
    assert "exam_id" in request["body"]["filterableAttributes"]


async def test_ensure_indexes_waits_for_the_settings_task(
    provider: MeilisearchProvider, recorder: Any
) -> None:
    """设置是异步任务，不等它落地就写入会因过滤字段未生效而失败。"""
    await provider.ensure_indexes()

    assert _find(recorder, method="GET", needle="/tasks/") is not None


# ---------------- 写入 ----------------


async def test_upsert_sends_documents_and_waits(
    provider: MeilisearchProvider, recorder: Any
) -> None:
    await provider.ensure_indexes()

    task_uid = await provider.upsert(indexes.POSTS_INDEX, [{"id": "1", "title": "标题"}])

    assert task_uid is not None
    request = _find(recorder, method="POST", needle=f"/indexes/{indexes.POSTS_INDEX}/documents")
    if request is None:
        request = _find(recorder, method="PUT", needle=f"/indexes/{indexes.POSTS_INDEX}/documents")
    assert request is not None
    payload = request["body"]
    documents = payload if isinstance(payload, list) else payload.get("documents", payload)
    assert documents[0]["id"] == "1"


async def test_upsert_of_empty_list_does_not_call_the_engine(
    provider: MeilisearchProvider, recorder: Any
) -> None:
    recorder.requests.clear()

    assert await provider.upsert(indexes.POSTS_INDEX, []) is None
    assert recorder.requests == []


async def test_delete_by_filter_sends_the_filter(
    provider: MeilisearchProvider, recorder: Any
) -> None:
    await provider.ensure_indexes()
    recorder.requests.clear()

    await provider.delete_by_filter(indexes.QUESTIONS_INDEX, "exam_id = 7")

    request = _find(recorder, method="POST", needle=f"/indexes/{indexes.QUESTIONS_INDEX}/documents")
    assert request is not None
    assert request["body"] == {"filter": "exam_id = 7"}


async def test_clear_deletes_all_documents(provider: MeilisearchProvider, recorder: Any) -> None:
    await provider.ensure_indexes()
    recorder.requests.clear()

    await provider.clear(indexes.POSTS_INDEX)

    request = _find(recorder, method="DELETE", needle=f"/indexes/{indexes.POSTS_INDEX}/documents")
    assert request is not None


async def test_delete_sends_document_ids(provider: MeilisearchProvider, recorder: Any) -> None:
    await provider.ensure_indexes()
    recorder.requests.clear()

    await provider.delete(indexes.POSTS_INDEX, ["3", "5"])

    request = _find(recorder, method="POST", needle=f"/indexes/{indexes.POSTS_INDEX}/documents")
    assert request is not None
    assert request["body"] == ["3", "5"]


# ---------------- 检索 ----------------


async def test_search_passes_query_limit_and_filter(
    provider: MeilisearchProvider, recorder: Any
) -> None:
    hits = await provider.search(indexes.QUESTIONS_INDEX, "Python", limit=5, filter="exam_id = 7")

    request = _find(recorder, method="POST", needle=f"/indexes/{indexes.QUESTIONS_INDEX}/search")
    assert request is not None
    body = request["body"]
    assert body["q"] == "Python"
    assert body["limit"] == 5
    assert body["filter"] == "exam_id = 7"
    # 高亮字段决定前端能不能显示片段
    assert body["attributesToHighlight"]

    assert hits[0]["title"] == "命中标题"
    assert hits[0]["_formatted"]["title"] == "<em>命中</em>标题"


async def test_search_without_filter_omits_it(provider: MeilisearchProvider, recorder: Any) -> None:
    await provider.search(indexes.POSTS_INDEX, "x", limit=3)

    request = _find(recorder, method="POST", needle=f"/indexes/{indexes.POSTS_INDEX}/search")
    assert request is not None
    assert request["body"].get("filter") is None


async def test_search_page_passes_offset_and_reads_estimated_total(
    provider: MeilisearchProvider, recorder: Any
) -> None:
    hits, total = await provider.search_page(indexes.POSTS_INDEX, "青瓷", limit=5, offset=10)

    request = _find(recorder, method="POST", needle=f"/indexes/{indexes.POSTS_INDEX}/search")
    assert request is not None
    assert request["body"]["offset"] == 10
    assert request["body"]["limit"] == 5
    assert total == 42
    assert len(hits) == 1


# ---------------- 状态与健康 ----------------


async def test_health_and_stats_are_parsed(provider: MeilisearchProvider, recorder: Any) -> None:
    await provider.ensure_indexes()

    assert await provider.health()
    stats = await provider.stats()

    assert stats["databaseSize"] == 1024
    assert indexes.POSTS_INDEX in stats["indexes"]


async def test_wait_reports_succeeded(provider: MeilisearchProvider) -> None:
    result = await provider.wait(42, timeout_ms=1000)

    assert result["status"] == "succeeded"
    assert result["uid"] == 42
