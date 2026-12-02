"""监控模块请求模型（规划书 11.5 / 11.6）。

前端上报的是**已解析好的结构化数据**（``ua-parser-js`` 等在前端跑），
后端只做白名单与长度校验后落库，不在服务端重复解析 UA。
"""

from __future__ import annotations

import json
from datetime import datetime
from decimal import Decimal
from typing import Any

from pydantic import BaseModel, Field, field_validator

from app.core.utils import to_db_utc
from app.modules.exam.proctor_models import ProctorEventType

#: 一次批量上报的事件条数上限：前端用 sendBeacon 攒包，给足余量即可
MAX_EVENTS_PER_REPORT = 50
#: 单条事件 payload 序列化后的最大字节数
MAX_EVENT_PAYLOAD_BYTES = 4096


class ClientInfoRequest(BaseModel):
    """考生环境信息上报（规划书 11.6）。"""

    submission_token: str = Field(min_length=1)
    os_name: str | None = Field(default=None, max_length=64)
    os_version: str | None = Field(default=None, max_length=64)
    browser_name: str | None = Field(default=None, max_length=64)
    browser_version: str | None = Field(default=None, max_length=64)
    device_type: str | None = Field(default=None, max_length=32)
    screen: str | None = Field(default=None, max_length=32)
    pixel_ratio: Decimal | None = Field(default=None, ge=0, le=Decimal("9.99"))
    language: str | None = Field(default=None, max_length=32)
    timezone: str | None = Field(default=None, max_length=64)
    fingerprint: str | None = Field(default=None, max_length=128)
    user_agent: str | None = Field(default=None, max_length=512)


class ProctorEventIn(BaseModel):
    """单条监考事件。"""

    event_type: str = Field(min_length=1, max_length=32)
    payload: dict[str, Any] | None = None
    #: 前端时间（ISO 8601）。仅用于还原现场，服务端时间另存 server_at
    occurred_at: datetime | None = None

    @field_validator("event_type")
    @classmethod
    def _known_type(cls, value: str) -> str:
        normalized = value.strip().lower()
        if normalized not in ProctorEventType.ALL_TYPES:
            raise ValueError(f"未知的事件类型：{value}")
        return normalized

    @field_validator("payload")
    @classmethod
    def _limit_payload_size(cls, value: dict[str, Any] | None) -> dict[str, Any] | None:
        if value is None:
            return None
        encoded = json.dumps(value, ensure_ascii=False, separators=(",", ":")).encode("utf-8")
        if len(encoded) > MAX_EVENT_PAYLOAD_BYTES:
            raise ValueError(f"事件载荷过大，上限 {MAX_EVENT_PAYLOAD_BYTES} 字节")
        return value

    @field_validator("occurred_at")
    @classmethod
    def _normalize_time(cls, value: datetime | None) -> datetime | None:
        return to_db_utc(value) if value is not None else None


class ProctorEventsRequest(BaseModel):
    """批量事件上报。"""

    submission_token: str = Field(min_length=1)
    events: list[ProctorEventIn] = Field(min_length=1, max_length=MAX_EVENTS_PER_REPORT)
