"""Alembic 迁移环境（异步）。

数据库地址从应用配置读取，不写在 alembic.ini 中；
模型通过 ``app.core.database.Base`` 的 metadata 自动发现，
新增模块时只需在下方 import 对应 models 模块。
"""

from __future__ import annotations

import asyncio
from logging.config import fileConfig

from sqlalchemy import LargeBinary, pool
from sqlalchemy.dialects import mysql
from sqlalchemy.engine import Connection
from sqlalchemy.ext.asyncio import async_engine_from_config

from alembic import context
from app.core.config import settings
from app.core.database import Base

# 注册模型元数据：新增模型后必须在此 import，否则 autogenerate 看不到表
from app.modules.auth import models  # noqa: F401
from app.modules.backup import models as backup_models  # noqa: F401
from app.modules.blog import models as blog_models  # noqa: F401
from app.modules.exam import models as exam_models  # noqa: F401
from app.modules.exam import proctor_models as exam_proctor_models  # noqa: F401
from app.modules.exam import submission_models as exam_submission_models  # noqa: F401
from app.modules.exam import wrongbook_models as exam_wrongbook_models  # noqa: F401
from app.modules.home import models as home_models  # noqa: F401
from app.modules.ops import models as ops_models  # noqa: F401
from app.modules.platform import models as platform_models  # noqa: F401
from app.modules.share import models as share_models  # noqa: F401
from app.modules.shell import models as shell_models  # noqa: F401
from app.modules.ssl import models as ssl_models  # noqa: F401
from app.modules.workspace import models as workspace_models  # noqa: F401

# MySQL 把 LargeBinary(n) 渲染成 TINYBLOB/BLOB/MEDIUMBLOB/LONGBLOB，反射回来不带长度
_BLOB_TYPES = (mysql.TINYBLOB, mysql.BLOB, mysql.MEDIUMBLOB, mysql.LONGBLOB)


def compare_type(
    context,
    inspected_column,
    metadata_column,
    inspected_type,
    metadata_type,
) -> bool | None:
    """自定义类型比较，消除 MySQL BLOB 家族的伪差异。

    模型写 ``LargeBinary(16)``，MySQL 实际存成 TINYBLOB；反射回来不带长度，
    默认比较会认为「类型变了」，于是每次 autogenerate 都生成一条无意义的
    ``alter_column``。这类差异不改变存储语义，故判定为相同。

    返回 ``False`` 表示「相同」，``None`` 表示交回默认比较逻辑。
    """
    if isinstance(metadata_type, LargeBinary) and isinstance(inspected_type, _BLOB_TYPES):
        return False
    return None


config = context.config
# configparser 默认启用 BasicInterpolation，会把 % 当作插值语法。
# 密码等值中若含 %（如 %40 转义的 @），必须写成 %% 才能安全存入；
# 读取时 configparser 会自动还原为单个 %。
config.set_main_option("sqlalchemy.url", settings.DATABASE_URL.replace("%", "%%"))

if config.config_file_name is not None:
    fileConfig(config.config_file_name)

target_metadata = Base.metadata


def run_migrations_offline() -> None:
    """离线模式：仅生成 SQL，不连接数据库。"""
    context.configure(
        url=settings.DATABASE_URL,
        target_metadata=target_metadata,
        literal_binds=True,
        dialect_opts={"paramstyle": "named"},
        compare_type=compare_type,
    )
    with context.begin_transaction():
        context.run_migrations()


def do_run_migrations(connection: Connection) -> None:
    context.configure(
        connection=connection,
        target_metadata=target_metadata,
        compare_type=compare_type,
        compare_server_default=True,
    )
    with context.begin_transaction():
        context.run_migrations()


async def run_async_migrations() -> None:
    """在线模式：使用异步引擎执行迁移。"""
    connectable = async_engine_from_config(
        config.get_section(config.config_ini_section, {}),
        prefix="sqlalchemy.",
        poolclass=pool.NullPool,
    )
    async with connectable.connect() as connection:
        await connection.run_sync(do_run_migrations)
    await connectable.dispose()


def run_migrations_online() -> None:
    asyncio.run(run_async_migrations())


if context.is_offline_mode():
    run_migrations_offline()
else:
    run_migrations_online()
