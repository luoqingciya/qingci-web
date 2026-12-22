"""IP 归属地解析（ip2region 离线库，由 Rust `qingci_accel` 执行 XDB 检索与缓存）。"""

from __future__ import annotations

from pathlib import Path

from loguru import logger

from app.core import accel
from app.core.config import BACKEND_DIR, settings

_warned_missing: set[Path] = set()


def xdb_path() -> Path:
    path = Path(settings.IP2REGION_XDB)
    return path if path.is_absolute() else (BACKEND_DIR / path).resolve()


def resolve_region(ip: str) -> str | None:
    """返回「省份」级归属地（如 ``江苏省``）；内网、文件缺失或解析失败返回 ``None``。"""
    path = xdb_path()
    if not path.is_file():
        if path not in _warned_missing:
            _warned_missing.add(path)
            logger.warning(
                "ip2region 数据文件不存在（{}），ip_region 将为空。"
                "请从 github.com/lionsoul2014/ip2region 下载 ip2region_v4.xdb 放到该位置",
                path,
            )
        return None
    return accel.ip2region_resolve_file(str(path), ip)
