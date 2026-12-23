"""动态运行时参数（存储在 ops_kv_state，支持后台热更新与多 worker 同步，无需重启容器）。

所有字段均为「可选覆盖」：未在后台设置或显式置空时自动回落到 ``settings.*`` 环境变量，
保证既有测试与传统 ``.env`` 部署零破坏。
"""

from __future__ import annotations

import json
import os
import threading
import time
from pathlib import Path
from typing import Any

from cryptography.fernet import Fernet, InvalidToken
from sqlalchemy.ext.asyncio import AsyncSession

from app.core.config import settings

KV_KEY = "runtime_app_settings"
_CACHE_TTL_SECONDS = 5.0

_lock = threading.Lock()
_cache: dict[str, Any] = {}
_cache_loaded_at: float = 0.0
_cache_file_mtime_ns: int = 0


def _runtime_cache_file() -> Path:
    return settings.cert_path / ".runtime-settings.json"


def _fernet() -> Fernet:
    return Fernet(settings.FERNET_KEY.encode("utf-8"))


def encrypt_runtime_secret(value: str | None) -> str | None:
    if not value:
        return None
    return _fernet().encrypt(value.encode("utf-8")).decode("ascii")


def decrypt_runtime_secret(value: str | None) -> str | None:
    if not value:
        return None
    try:
        return _fernet().decrypt(value.encode("ascii")).decode("utf-8")
    except InvalidToken:
        return None


def invalidate_runtime_cache() -> None:
    global _cache, _cache_loaded_at, _cache_file_mtime_ns
    with _lock:
        _cache = {}
        _cache_loaded_at = 0.0
        _cache_file_mtime_ns = 0


def _write_cache_file_sync(data: dict[str, Any]) -> int:
    path = _runtime_cache_file()
    try:
        path.parent.mkdir(parents=True, exist_ok=True)
        tmp = path.with_suffix(".json.tmp")
        payload = json.dumps(data, ensure_ascii=False, separators=(",", ":")).encode("utf-8")
        fd = os.open(str(tmp), os.O_WRONLY | os.O_CREAT | os.O_TRUNC, 0o600)
        try:
            os.write(fd, payload)
        finally:
            os.close(fd)
        os.replace(str(tmp), str(path))
        return path.stat().st_mtime_ns
    except OSError:
        return 0


def set_runtime_cache(data: dict[str, Any], *, persist_file: bool = True) -> None:
    global _cache, _cache_loaded_at, _cache_file_mtime_ns
    mtime_ns = _write_cache_file_sync(data) if persist_file else _cache_file_mtime_ns
    with _lock:
        _cache = dict(data)
        _cache_loaded_at = time.monotonic()
        if mtime_ns:
            _cache_file_mtime_ns = mtime_ns


def get_runtime_snapshot() -> dict[str, Any]:
    global _cache, _cache_loaded_at, _cache_file_mtime_ns
    path = _runtime_cache_file()
    try:
        stat_mtime_ns = path.stat().st_mtime_ns
    except OSError:
        stat_mtime_ns = 0

    with _lock:
        if stat_mtime_ns and stat_mtime_ns != _cache_file_mtime_ns:
            try:
                loaded = json.loads(path.read_text(encoding="utf-8"))
                if isinstance(loaded, dict):
                    _cache = loaded
                    _cache_loaded_at = time.monotonic()
                    _cache_file_mtime_ns = stat_mtime_ns
            except (OSError, json.JSONDecodeError):
                pass
        return dict(_cache)


async def refresh_runtime_settings(db: AsyncSession) -> dict[str, Any]:
    from app.modules.ops.service import get_kv_state

    data = await get_kv_state(db, KV_KEY) or {}
    set_runtime_cache(data, persist_file=bool(data))
    return data


def effective_ai_config() -> tuple[bool, str | None, str | None, str | None, float]:
    """返回 ``(enabled, base_url, api_key, model, timeout)``。"""
    snap = get_runtime_snapshot()
    enabled = (
        bool(snap["ai_enabled"]) if snap.get("ai_enabled") is not None else settings.AI_ENABLED
    )
    base_url = snap.get("ai_base_url") or settings.AI_BASE_URL
    enc_key = snap.get("ai_api_key_encrypted")
    api_key = decrypt_runtime_secret(enc_key) if enc_key else settings.AI_API_KEY
    model = snap.get("ai_model") or settings.AI_MODEL
    timeout_raw = snap.get("ai_timeout")
    timeout = float(timeout_raw) if timeout_raw is not None else float(settings.AI_TIMEOUT)
    return enabled, base_url, api_key, model, timeout


def effective_upload_config() -> tuple[int, int, int]:
    """返回 ``(upload_max_size_mb, image_max_edge, image_quality)``。"""
    snap = get_runtime_snapshot()
    max_mb = (
        int(snap["upload_max_size_mb"])
        if snap.get("upload_max_size_mb") is not None
        else settings.UPLOAD_MAX_SIZE_MB
    )
    max_edge = (
        int(snap["image_max_edge"])
        if snap.get("image_max_edge") is not None
        else settings.IMAGE_MAX_EDGE
    )
    quality = (
        int(snap["image_quality"])
        if snap.get("image_quality") is not None
        else settings.IMAGE_QUALITY
    )
    return max_mb, max_edge, quality


def effective_maintenance_config() -> tuple[int, int]:
    """返回 ``(db_maintenance_interval_hours, snapshot_retain_days)``。"""
    snap = get_runtime_snapshot()
    interval = (
        int(snap["db_maintenance_interval_hours"])
        if snap.get("db_maintenance_interval_hours") is not None
        else settings.DB_MAINTENANCE_INTERVAL_HOURS
    )
    retain = (
        int(snap["snapshot_retain_days"])
        if snap.get("snapshot_retain_days") is not None
        else settings.SNAPSHOT_RETAIN_DAYS
    )
    return interval, retain
