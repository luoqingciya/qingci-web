"""数据库连接与会话管理（SQLAlchemy 2.0 async + asyncmy）。

约定：

- 数据库统一存 UTC 时间；
- ``get_db`` 只负责会话生命周期与异常回滚，**不隐式提交**，
  写操作由 service 层显式 ``await db.commit()``。
"""

from __future__ import annotations

from collections.abc import AsyncGenerator
from typing import Any, cast

from sqlalchemy import CursorResult, MetaData, text
from sqlalchemy.ext.asyncio import AsyncSession, async_sessionmaker, create_async_engine
from sqlalchemy.orm import DeclarativeBase

from app.core.config import settings

# 约束命名约定：保证 Alembic autogenerate 能稳定识别索引与约束
NAMING_CONVENTION = {
    "ix": "ix_%(column_0_label)s",
    "uq": "uq_%(table_name)s_%(column_0_name)s",
    "ck": "ck_%(table_name)s_%(constraint_name)s",
    "fk": "fk_%(table_name)s_%(column_0_name)s_%(referred_table_name)s",
    "pk": "pk_%(table_name)s",
}


class Base(DeclarativeBase):
    """所有 ORM 模型的基类。"""

    metadata = MetaData(naming_convention=NAMING_CONVENTION)


engine = create_async_engine(
    settings.DATABASE_URL,
    echo=settings.DB_ECHO,
    pool_pre_ping=True,
    pool_recycle=3600,
    pool_size=10,
    max_overflow=20,
)

SessionLocal = async_sessionmaker(
    engine,
    class_=AsyncSession,
    expire_on_commit=False,
    autoflush=False,
)


async def get_db() -> AsyncGenerator[AsyncSession, None]:
    """FastAPI 依赖：提供一个数据库会话。"""
    async with SessionLocal() as session:
        try:
            yield session
        except Exception:
            await session.rollback()
            raise


async def check_database() -> tuple[bool, str]:
    """探测数据库连通性，返回 ``(是否可用, 描述)``。"""
    try:
        async with engine.connect() as conn:
            version = (await conn.execute(text("SELECT VERSION()"))).scalar_one()
        return True, str(version)
    except Exception as exc:
        return False, str(exc)


async def dispose_engine() -> None:
    """关闭连接池，应用退出时调用。"""
    await engine.dispose()


def affected_rows(result: Any) -> int:
    """取 DML（DELETE/UPDATE）的受影响行数。

    ``AsyncSession.execute`` 的静态类型是 ``Result``，但 DML 在运行时返回
    ``CursorResult``（带 ``rowcount``），故此处显式收窄类型。
    """
    return int(cast("CursorResult[Any]", result).rowcount or 0)
