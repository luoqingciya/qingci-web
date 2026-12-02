"""IP 归属地解析（ip2region 离线库，规划书 11.6 的 ``ip_region`` 字段）。

数据文件 ``data/ip2region_v4.xdb``（约 11MB，**不入库不入发布包**）：
从 https://github.com/lionsoul2014/ip2region （``data/ip2region_v4.xdb``）
下载后放到 ``backend/data/``，路径可用 ``IP2REGION_XDB`` 覆盖。

文件缺失时整体降级——``resolve_region`` 恒为 ``None``（与 D22 记录的
「未接入时保持为空」行为一致），**不影响考生上报主流程**。官方绑定
（Apache-2.0）已 vendored 到 ``vendor/ip2region``，内部 import 改为相对导入。
"""

from __future__ import annotations

from functools import lru_cache
from pathlib import Path

from loguru import logger

from app.core.config import BACKEND_DIR, settings

#: 明确无归属地的标记串（内网 / 保留地址 / 未知）
_NONE_MARKERS = {"0", "", "内网IP", "保留IP", "Reserved"}


def xdb_path() -> Path:
    path = Path(settings.IP2REGION_XDB)
    return path if path.is_absolute() else (BACKEND_DIR / path).resolve()


@lru_cache(maxsize=1)
def _load_buffer() -> bytes | None:
    """整个 xdb 读进内存（一次 ~11MB），之后查询零 IO；缺失时降级返回 None。"""
    path = xdb_path()
    if not path.is_file():
        logger.warning(
            "ip2region 数据文件不存在（{}），ip_region 将为空。"
            "请从 github.com/lionsoul2014/ip2region 下载 ip2region_v4.xdb 放到该位置",
            path,
        )
        return None
    return path.read_bytes()


def resolve_region(ip: str) -> str | None:
    """返回「省份」级归属地（如 ``江苏省``）；内网与解析失败返回 ``None``。

    xdb 以 content-buffer 模式加载（文件读进内存一次，查询零 IO），
    ``Searcher`` 只读 buffer，跨线程共享安全。
    """
    buffer = _load_buffer()
    if buffer is None:
        return None
    try:
        from app.modules.exam.vendor.ip2region import searcher, util

        instance = searcher.new_with_buffer(util.IPv4, buffer)
        raw = instance.search(ip)
    except Exception:
        # 非法 IP（本机上报走反代头，可能是 IPv6 等 v4 库覆盖不了的形态）
        return None
    if not raw:
        return None

    # 新版数据格式：国家|省份|城市|区县|ISP（如 中国|江苏省|南京市|0|CN）
    parts = raw.split("|")
    for candidate in parts[1:4]:
        if candidate and candidate not in _NONE_MARKERS:
            return candidate
    return None
