"""进程内 TTL 缓存（规划书 3.8）。

不引入 Redis：单账号个人站，缓存只用于降低热点读的重复查询。
本模块只提供通用容器，各业务模块按自己的 TTL 与命名空间实例化。

**多 worker 注意**：进程内缓存意味着生产（``--workers 2``）下每个 worker 各持一份副本，
写入方 ``invalidate()`` 只对当前进程生效，其它 worker 仍会命中旧值直到 TTL 到期。
因此本缓存只适用于「读多写少且允许短暂不一致」的数据。
"""

from __future__ import annotations

from collections.abc import Hashable
from typing import Generic, TypeVar

from cachetools import TTLCache

T = TypeVar("T")

# 已创建的缓存实例登记表，供统一清空（测试与运维用）
_REGISTRY: list[SimpleCache[object]] = []


class SimpleCache(Generic[T]):
    """带 TTL 与容量上限的进程内缓存。"""

    def __init__(self, *, ttl: float, maxsize: int = 256) -> None:
        self._cache: TTLCache = TTLCache(maxsize=maxsize, ttl=ttl)
        _REGISTRY.append(self)  # type: ignore[arg-type]

    def get(self, key: Hashable) -> T | None:
        return self._cache.get(key)

    def set(self, key: Hashable, value: T) -> None:
        self._cache[key] = value

    def invalidate(self, key: Hashable) -> None:
        """删除单个键。"""
        self._cache.pop(key, None)

    def clear(self) -> None:
        """清空全部键。数据变更后调用。"""
        self._cache.clear()

    def __len__(self) -> int:
        return len(self._cache)


def clear_all_caches() -> None:
    """清空所有已登记的缓存。

    测试用例之间必须调用，否则上一用例写入的缓存会污染下一用例。
    """
    for cache in _REGISTRY:
        cache.clear()
