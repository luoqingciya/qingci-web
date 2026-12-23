"""搜索服务提供方抽象（规划书第十二章）。

沿用 P5 的 AI provider 模式：

- **协议先行**：业务代码只依赖 :class:`SearchProvider`，换 Meilisearch 或别的引擎
  都不影响上层；
- **开关控制**：``MEILI_ENABLED=false`` 时不构造 provider，搜索端点统一抛
  ``SEARCH_UNAVAILABLE``，写入侧的索引同步直接跳过；
- **测试注入**：:func:`set_provider_override` 注入内存假实现，
  单测不必依赖一个真实运行的 Meilisearch。

**搜索永远不能影响主流程**：索引推送走后台任务且吞掉异常只记日志，
搜索失败返回业务错误而不是 500——博客照常能写，只是搜不到。
"""

from __future__ import annotations

from typing import Any, Protocol, runtime_checkable

from loguru import logger

from app.core.config import settings
from app.core.errors import BizError, ErrorCode


@runtime_checkable
class SearchProvider(Protocol):
    """搜索引擎抽象。"""

    name: str

    async def health(self) -> dict[str, Any]:
        """连通性检查。不可用时抛异常。"""
        ...

    async def ensure_indexes(self) -> list[str]:
        """建立/更新索引设置，返回处理过的索引名。"""
        ...

    async def upsert(self, index: str, documents: list[dict[str, Any]]) -> int | None:
        """写入或覆盖文档，返回任务 id（引擎不同可能为 ``None``）。"""
        ...

    async def delete(self, index: str, document_ids: list[str]) -> int | None:
        """删除文档，返回任务 id。"""
        ...

    async def delete_by_filter(self, index: str, filter: str) -> int | None:
        """按过滤条件批量删除文档，返回任务 id。

        整场考试重推题目时用它先清旧文档：只 upsert 的话，
        ``replace`` 导入删掉的题会永远留在索引里。
        """
        ...

    async def clear(self, index: str) -> int | None:
        """清空索引（重建前使用），返回任务 id。"""
        ...

    async def search(
        self, index: str, query: str, *, limit: int, filter: str | None = None
    ) -> list[dict[str, Any]]:
        """检索，返回命中文档列表（含引擎附加的高亮字段）。"""
        ...

    async def search_page(
        self,
        index: str,
        query: str,
        *,
        limit: int,
        offset: int = 0,
        filter: str | None = None,
    ) -> tuple[list[dict[str, Any]], int]:
        """分页检索，返回 ``(命中文档列表, 引擎估计总命中数)``。"""
        ...

    async def stats(self) -> dict[str, Any]:
        """各索引的文档数量等信息。"""
        ...

    async def wait(self, task_uid: int, *, timeout_ms: int = 3000) -> dict[str, Any]:
        """等待任务完成（规划书第十二章：轮询直到 succeeded）。"""
        ...


def _as_dict(value: Any) -> dict[str, Any]:
    """把 SDK 的 pydantic 响应模型转成 dict，**保留 camelCase 字段名**。

    直接用 ``dict(model)`` 得到的是 Python 字段名（``database_size``），
    而 Meilisearch 的 API 与前端都用 camelCase（``databaseSize``）——
    两者混用会让「字段名对不对」变成只有真机才能发现的坑。
    """
    if isinstance(value, dict):
        return value
    dump = getattr(value, "model_dump", None)
    if callable(dump):
        return dict(dump(by_alias=True))
    return dict(value)


class MeilisearchProvider:
    """Meilisearch 实现。

    惰性构造：``AsyncClient`` 内部维护 httpx 连接池，因此整个进程复用一个实例，
    由 ``app.main`` 的 lifespan 在退出时关闭。
    """

    name = "meilisearch"

    def __init__(self, url: str, api_key: str | None, *, timeout: int = 5) -> None:
        # 延迟导入：未启用搜索时不必加载 SDK
        from meilisearch_python_sdk import AsyncClient

        self._client = AsyncClient(url, api_key, timeout=timeout)

    async def aclose(self) -> None:
        await self._client.aclose()

    async def health(self) -> dict[str, Any]:
        return _as_dict(await self._client.health())

    async def ensure_indexes(self) -> list[str]:
        from app.modules.search.indexes import INDEX_SETTINGS

        handled: list[str] = []
        for uid, spec in INDEX_SETTINGS.items():
            index = await self._client.get_or_create_index(uid, primary_key=spec.primary_key)
            # 设置更新也是异步任务，必须等它落地，否则紧随其后的写入
            # 会因为 filterable_attributes 还没生效而失败
            task = await index.update_settings(spec.settings())
            result = await self._client.wait_for_task(task.task_uid, timeout_in_ms=10_000)
            if result.status != "succeeded":
                raise RuntimeError(f"索引 {uid} 设置未生效")
            handled.append(uid)
        return handled

    async def upsert(self, index: str, documents: list[dict[str, Any]]) -> int | None:
        if not documents:
            return None
        task = await self._client.index(index).add_documents(documents)
        return task.task_uid

    async def delete(self, index: str, document_ids: list[str]) -> int | None:
        if not document_ids:
            return None
        task = await self._client.index(index).delete_documents(document_ids)
        return task.task_uid

    async def delete_by_filter(self, index: str, filter: str) -> int | None:
        task = await self._client.index(index).delete_documents_by_filter(filter)
        return task.task_uid

    async def clear(self, index: str) -> int | None:
        task = await self._client.index(index).delete_all_documents()
        return task.task_uid

    async def search_page(
        self,
        index: str,
        query: str,
        *,
        limit: int,
        offset: int = 0,
        filter: str | None = None,
    ) -> tuple[list[dict[str, Any]], int]:
        result = await self._client.index(index).search(
            query,
            limit=limit,
            offset=offset,
            filter=filter,
            attributes_to_highlight=["title", "summary", "stem", "content"],
            show_ranking_score=True,
        )
        hits = [dict(hit) for hit in result.hits]
        estimated = getattr(result, "estimated_total_hits", None)
        total = int(estimated) if estimated is not None else len(hits)
        return hits, total

    async def search(
        self, index: str, query: str, *, limit: int, filter: str | None = None
    ) -> list[dict[str, Any]]:
        hits, _ = await self.search_page(index, query, limit=limit, offset=0, filter=filter)
        return hits

    async def stats(self) -> dict[str, Any]:
        return _as_dict(await self._client.get_all_stats())

    async def wait(self, task_uid: int, *, timeout_ms: int = 3000) -> dict[str, Any]:
        task = await self._client.wait_for_task(task_uid, timeout_in_ms=timeout_ms)
        return {
            # TaskResult 用的是 uid（TaskInfo 才是 task_uid），两者容易混
            "uid": task.uid,
            "status": task.status,
            "error": task.error,
        }


_provider_override: SearchProvider | None = None
_cached_provider: MeilisearchProvider | None = None


def set_provider_override(provider: SearchProvider | None) -> None:
    """测试用：注入假 provider；传 ``None`` 恢复为按配置构造。"""
    global _provider_override
    _provider_override = provider


def get_provider() -> SearchProvider | None:
    """取当前 provider；未启用搜索时返回 ``None``。

    注意这里**不抛异常**：调用方（写入侧的索引同步）需要区分「没启用」与「启用了但坏了」，
    前者静默跳过，后者记日志。
    """
    global _cached_provider
    if _provider_override is not None:
        return _provider_override
    if not settings.MEILI_ENABLED:
        return None
    if _cached_provider is None:
        _cached_provider = MeilisearchProvider(
            settings.MEILI_URL, settings.MEILI_MASTER_KEY, timeout=settings.MEILI_TIMEOUT
        )
    return _cached_provider


async def close_provider() -> None:
    """应用退出时关闭连接池。"""
    global _cached_provider
    if _cached_provider is not None:
        try:
            await _cached_provider.aclose()
        except Exception:  # pragma: no cover - 退出路径，失败无补救意义
            logger.warning("关闭 Meilisearch 客户端失败", exc_info=True)
        _cached_provider = None


def require_provider() -> SearchProvider:
    """需要搜索可用时使用；未启用或不可用抛 ``SEARCH_UNAVAILABLE``。"""
    provider = get_provider()
    if provider is None:
        raise BizError(ErrorCode.SEARCH_UNAVAILABLE, "搜索功能未启用")
    return provider
