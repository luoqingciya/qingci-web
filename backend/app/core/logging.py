"""日志配置（loguru）。

- 控制台（stderr）始终输出，容器部署由 Docker / 1Panel 的日志驱动做轮转；
- 本地开发可额外落盘到 ``logs/app.log``，按天切割，保留 30 天；
- 接管 uvicorn 与 sqlalchemy 的标准库日志。

**生产环境默认不落盘**：``uvicorn --workers 2`` 时两个进程会同时向同一个
``logs/app.log`` 挂载 ``rotation="00:00"``，而 loguru 的 ``enqueue=True`` 只是
**进程内**线程队列，没有跨进程文件锁——午夜轮转时并发重命名会让日志丢失，
甚至让其中一个 worker 持续写入已被 unlink 的旧 inode。
容器日志走 stdout 交给日志驱动，天然按容器聚合与轮转。
"""

from __future__ import annotations

import logging
import sys
from collections import deque
from datetime import UTC, timezone
from threading import Lock
from types import FrameType
from typing import TYPE_CHECKING
from zoneinfo import ZoneInfo, ZoneInfoNotFoundError

from loguru import logger

if TYPE_CHECKING:
    from loguru import Record

from app.core.config import settings

CONSOLE_FORMAT = (
    "<green>{time:YYYY-MM-DD HH:mm:ss.SSS}</green> | "
    "<level>{level: <8}</level> | "
    "<cyan>{name}</cyan>:<cyan>{function}</cyan>:<cyan>{line}</cyan> - <level>{message}</level>"
)
FILE_FORMAT = "{time:YYYY-MM-DD HH:mm:ss.SSS} | {level: <8} | {name}:{function}:{line} - {message}"

# 日志时间统一按 `settings.LOG_TIMEZONE` 显示。
#
# loguru 的 `{time}` 用的是**进程本地时区**，而容器默认是 UTC —— 日志时间会比北京时间
# 少 8 小时，排查时很容易把「几点出的问题」看错。这里把记录的时间转成配置的时区再格式化，
# **不依赖容器的 TZ 设置**，换环境也不会变。
#
# ⚠️ 这**只影响日志显示**：业务时间一律用 `core.utils` 的 UTC 函数，与容器时区无关。
_LOG_TZ: ZoneInfo | timezone
try:
    _LOG_TZ = ZoneInfo(settings.LOG_TIMEZONE)
except ZoneInfoNotFoundError:  # pragma: no cover - 时区名配错就退回 UTC，不影响启动
    _LOG_TZ = UTC


def _apply_log_timezone(record: Record) -> None:
    record["time"] = record["time"].astimezone(_LOG_TZ)


logger.configure(patcher=_apply_log_timezone)

_INTERCEPTED_LOGGERS = ("uvicorn", "uvicorn.error", "uvicorn.access", "sqlalchemy.engine")
_RING_LOCK = Lock()
_LOG_RING: deque[str] = deque(maxlen=600)


def _ring_sink(message: str) -> None:
    line = message.rstrip("\r\n")
    with _RING_LOCK:
        _LOG_RING.append(line)


def get_recent_log_lines(limit: int = 200) -> list[str]:
    """返回进程内最近的格式化日志行（无文件日志时供后台运维日志页兜底读取）。"""
    capped = max(1, min(600, limit))
    with _RING_LOCK:
        items = list(_LOG_RING)
    return items[-capped:]


class InterceptHandler(logging.Handler):
    """把标准库 logging 的记录转发给 loguru。"""

    def emit(self, record: logging.LogRecord) -> None:
        try:
            level: str | int = logger.level(record.levelname).name
        except ValueError:
            level = record.levelno
        frame: FrameType | None = logging.currentframe()
        depth = 2
        while frame and frame.f_code.co_filename == logging.__file__:
            frame = frame.f_back
            depth += 1
        logger.opt(depth=depth, exception=record.exc_info).log(level, record.getMessage())


def setup_logging() -> None:
    """初始化日志。应用启动时调用一次。"""
    logger.remove()
    logger.add(
        sys.stderr,
        level=settings.LOG_LEVEL,
        format=CONSOLE_FORMAT,
        colorize=True,
        backtrace=False,
        diagnose=False,
    )

    logger.add(
        _ring_sink,
        level=settings.LOG_LEVEL,
        format=FILE_FORMAT,
        backtrace=False,
        diagnose=False,
    )

    if settings.log_to_file:
        settings.log_dir.mkdir(parents=True, exist_ok=True)
        logger.add(
            settings.log_dir / "app.log",
            level=settings.LOG_LEVEL,
            format=FILE_FORMAT,
            rotation="00:00",
            retention="30 days",
            encoding="utf-8",
            # 单进程内跨线程安全；**不跨进程**，见模块开头的说明
            enqueue=True,
            backtrace=False,
            diagnose=False,
        )
    elif settings.LOG_DIR.strip():
        # All-in-One 等多 worker 生产场景：以纯追加模式写入 LOG_DIR/app.log（不做进程内轮转），
        # 由外层容器 entrypoint 的 copytruncate 统一按大小轮转，避免多进程 rename 竞态。
        try:
            settings.log_dir.mkdir(parents=True, exist_ok=True)
            logger.add(
                settings.log_dir / "app.log",
                level=settings.LOG_LEVEL,
                format=FILE_FORMAT,
                rotation=None,
                encoding="utf-8",
                enqueue=True,
                backtrace=False,
                diagnose=False,
            )
        except OSError:
            pass

    logging.basicConfig(handlers=[InterceptHandler()], level=0, force=True)
    for name in _INTERCEPTED_LOGGERS:
        std_logger = logging.getLogger(name)
        std_logger.handlers = [InterceptHandler()]
        std_logger.propagate = False
