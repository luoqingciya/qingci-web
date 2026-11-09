"""共享依赖类型别名。

业务路由直接使用这些别名，避免各模块重复书写 ``Depends``。
数据库会话别名 ``DbSession`` 统一使用 ``app.modules.auth.dependencies`` 里的
定义（会话注入与登录态装配在同一处），core 不再重复导出。
"""

from __future__ import annotations

from app.core.pagination import PageDep, PageParams

__all__ = ["PageDep", "PageParams"]
