"""通用 CRUD 助手。

各业务模块的 ``update_*`` 长期复制同一段「``model_dump(exclude_unset=True)``
→ 空值检查 → 逐字段拒绝 None → ``setattr`` 循环」模式，本模块把它收敛成
两个函数：``extract_patch`` 负责从 pydantic payload 得到一份校验过的 dict，
``apply_patch`` 负责把 dict 落到 ORM 对象上。模块特有的业务校验
（slug 查重、配图约束等）留在各自 service 里。
"""

from __future__ import annotations

from collections.abc import Mapping, Sequence
from typing import Any

from pydantic import BaseModel

from app.core.errors import BizError, ErrorCode
from app.core.utils import utc_now_naive


def extract_patch(
    payload: BaseModel,
    *,
    require_non_empty: bool = True,
    not_null_fields: Sequence[str] = (),
) -> dict[str, Any]:
    """从 payload 提取 patch 字典。

    - ``require_non_empty=True``：一个字段都没传视为参数错误（多数更新接口如此）；
    - ``not_null_fields``：这些字段显式传 ``null`` 直接拒绝——NOT NULL 列不接受
      显式 null，``exclude_unset`` 已能区分「未传」与「传了 null」，这里只挡后者，
      避免写库时才抛 ``IntegrityError``。
    """
    values = payload.model_dump(exclude_unset=True)
    if require_non_empty and not values:
        raise BizError(ErrorCode.PARAM_INVALID, "没有需要更新的字段")
    for field in not_null_fields:
        if field in values and values[field] is None:
            raise BizError(ErrorCode.PARAM_INVALID, f"{field} 不能为 null")
    return values


def apply_patch(
    obj: Any,
    values: Mapping[str, Any],
    *,
    touch_updated_at: bool = True,
) -> None:
    """把 patch 字段逐个 ``setattr`` 到 ORM 对象上。

    ``touch_updated_at=True`` 时同步刷新 ``updated_at``（模型没有该列时传 ``False``）。
    """
    for field, value in values.items():
        setattr(obj, field, value)
    if touch_updated_at:
        obj.updated_at = utc_now_naive()
