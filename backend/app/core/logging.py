"""日志配置（loguru）。

- 输出到 ``logs/app.log``，按天切割，保留 30 天；
- 同时输出控制台，1Panel 可直接查看；
- 接管 uvicorn 与 sqlalchemy 的标准库日志。
"""

from __future__ import annotations

import logging
import sys
from datetime import UTC
from types import FrameType
from typing import Any
from zoneinfo import ZoneInfo, ZoneInfoNotFoundError

from loguru import logger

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
try:
    _LOG_TZ = ZoneInfo(settings.LOG_TIMEZONE)
except ZoneInfoNotFoundError:  # pragma: no cover - 时区名配错就退回 UTC，不影响启动
    _LOG_TZ = UTC


def _apply_log_timezone(record: dict[str, Any]) -> None:
    record["time"] = record["time"].astimezone(_LOG_TZ)


logger.configure(patcher=_apply_log_timezone)

_INTERCEPTED_LOGGERS = ("uvicorn", "uvicorn.error", "uvicorn.access", "sqlalchemy.engine")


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
    settings.log_dir.mkdir(parents=True, exist_ok=True)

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
        settings.log_dir / "app.log",
        level=settings.LOG_LEVEL,
        format=FILE_FORMAT,
        rotation="00:00",
        retention="30 days",
        encoding="utf-8",
        enqueue=True,
        backtrace=False,
        diagnose=False,
    )

    logging.basicConfig(handlers=[InterceptHandler()], level=0, force=True)
    for name in _INTERCEPTED_LOGGERS:
        std_logger = logging.getLogger(name)
        std_logger.handlers = [InterceptHandler()]
        std_logger.propagate = False
