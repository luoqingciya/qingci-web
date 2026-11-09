"""core/cache.py 的行为钉子。

统计缓存（``_STATS_CACHE``）落地后，TTL 过期路径是回归高危区：
一旦过期判定失效，统计页会永远读到旧值。这里把三个关键行为钉死。
"""

from __future__ import annotations

import time

from app.core.cache import SimpleCache, clear_all_caches


def test_set_get_roundtrip() -> None:
    cache: SimpleCache[dict[str, int]] = SimpleCache(ttl=60, maxsize=8)

    cache.set("k", {"v": 1})

    assert cache.get("k") == {"v": 1}
    assert len(cache) == 1


def test_ttl_expiry() -> None:
    cache: SimpleCache[int] = SimpleCache(ttl=0.05, maxsize=8)

    cache.set("k", 1)
    assert cache.get("k") == 1

    time.sleep(0.2)  # 留 4 倍余量，避免慢机器上的偶发失败

    assert cache.get("k") is None
    assert len(cache) == 0


def test_invalidate_single_key() -> None:
    cache: SimpleCache[int] = SimpleCache(ttl=60, maxsize=8)

    cache.set("a", 1)
    cache.set("b", 2)
    cache.invalidate("a")

    assert cache.get("a") is None
    assert cache.get("b") == 2


def test_invalidate_missing_key_is_noop() -> None:
    cache: SimpleCache[int] = SimpleCache(ttl=60, maxsize=8)

    cache.invalidate("never-set")  # 不应抛错

    assert len(cache) == 0


def test_registry_clear_affects_all_instances() -> None:
    """conftest 靠 clear_all_caches() 隔离用例——它必须清到每一个实例。"""
    first: SimpleCache[int] = SimpleCache(ttl=60, maxsize=8)
    second: SimpleCache[int] = SimpleCache(ttl=60, maxsize=8)

    first.set("k", 1)
    second.set("k", 2)
    clear_all_caches()

    assert first.get("k") is None
    assert second.get("k") is None
