"""服务器端运维命令。

**为什么需要它**：本项目的密码是登录的一条腿，但站点没有邮箱，发不了重置链接。
一旦「忘记密码 + Passkey 设备全丢」，用户就被彻底锁在门外。能登上服务器的人
按定义就是这台机器的所有者，因此把重置入口放在这里，而不是做成一个
公开的重置接口——后者在没有邮箱验证的前提下等于给攻击者留门。

用法（在 ``backend/`` 目录下）::

    .venv/bin/python -m app.cli status                    # 看账号状态
    .venv/bin/python -m app.cli reset-password            # 交互式输入新密码（推荐）
    .venv/bin/python -m app.cli reset-password --stdin    # 从标准输入读，便于脚本
    .venv/bin/python -m app.cli unlock                    # 只解除登录锁定

``reset-password`` 会同时解除登录锁定（否则改完密码仍被锁着，很困惑）。
"""

from __future__ import annotations

import argparse
import asyncio
import getpass
import sys
from collections.abc import Callable
from datetime import timedelta
from typing import Any

from sqlalchemy import select
from sqlalchemy.ext.asyncio import AsyncSession

from app.core.config import settings
from app.core.database import SessionLocal, dispose_engine
from app.core.utils import to_iso8601, utc_now_naive
from app.modules.auth import repository as repo
from app.modules.auth.models import User
from app.modules.auth.passkey_store import SqlCredentialRepository
from app.modules.auth.password import (
    hash_password,
    validate_password_strength,
)
from app.modules.exam import proctor_service
from app.modules.notify import service as notify_service
from app.modules.search.provider import close_provider as close_search_provider
from app.modules.upload import cleanup
from app.modules.upload.scenes import format_size

SessionFactory = Callable[[], AsyncSession]


async def _load_user(db: AsyncSession, username: str | None) -> User:
    """取账号。单账号体系，默认取唯一那个。"""
    if username:
        user = await repo.get_user_by_username(db, username)
    else:
        user = (await db.execute(select(User).order_by(User.id).limit(1))).scalar_one_or_none()
    if user is None:
        raise SystemExit("找不到账号" + (f"：{username}" if username else "（users 表为空）"))
    return user


async def cmd_status(db: AsyncSession, args: argparse.Namespace) -> int:
    user = await _load_user(db, args.username)
    credentials = await SqlCredentialRepository(db).list_by_user(str(user.id))
    totp = await repo.get_totp(db, user.id)
    now = utc_now_naive()
    locked = user.locked_until is not None and user.locked_until > now

    print(f"账号            {user.username}（{user.display_name}）")
    print(f"密码            {'已设置' if user.password_hash else '未设置'}")
    print(f"最近改密        {to_iso8601(user.password_changed_at) or '—'}")
    print(f"Passkey         {len(credentials)} 枚")
    print(f"TOTP            {'已绑定' if totp and totp.confirmed else '未绑定'}")
    print(f"未用恢复码      {await repo.count_unused_recovery_codes(db, user.id)} 个")
    print(f"连续失败        {user.failed_login_count} 次")
    if locked:
        left = int((user.locked_until - now).total_seconds())  # type: ignore[operator]
        print(f"登录锁定        还有 {left} 秒")
    else:
        print("登录锁定        无")
    return 0


def _read_new_password(args: argparse.Namespace) -> str:
    if args.stdin:
        return sys.stdin.readline().rstrip("\n")
    password = getpass.getpass("新密码：")
    confirm = getpass.getpass("再输一次：")
    if password != confirm:
        raise SystemExit("两次输入不一致")
    return password


async def cmd_reset_password(db: AsyncSession, args: argparse.Namespace) -> int:
    password = _read_new_password(args)
    user = await _load_user(db, args.username)
    reason = validate_password_strength(password, username=user.username)
    if reason is not None:
        raise SystemExit(f"密码强度不足：{reason}")

    await repo.set_password_hash(db, user, hash_password(password))
    # 一并解锁：改完密码却仍被锁着会让人以为没生效
    await repo.reset_login_failures(db, user)
    # 密码可能已泄露，重置后必须踢掉所有会话
    revoked = await repo.delete_sessions_for_user(db, user.id)
    await db.commit()

    print(f"已重置 {user.username} 的密码，已解除锁定，作废 {revoked} 个会话")
    print("提示：Passkey 与 TOTP 不受影响，仍可照常使用。")
    return 0


async def cmd_unlock(db: AsyncSession, args: argparse.Namespace) -> int:
    user = await _load_user(db, args.username)
    await repo.reset_login_failures(db, user)
    await db.commit()
    print(f"已解除 {user.username} 的登录锁定")
    return 0


async def cmd_purge_orphans(db: AsyncSession, args: argparse.Namespace) -> int:
    """巡检 ``uploads/`` 下的孤儿文件（没有任何地方引用的图片）。

    对应规划书 196 行的「每周巡检清理孤儿文件」。

    **默认只报告不删**：孤儿判定依赖「引用来源扫描得够全」，漏扫一处就会误删。
    建议先跑一次看报告，确认无误后再配成带 ``--force`` 的每周计划任务。
    """
    result = await cleanup.purge_orphans(db, dry_run=not args.force)

    if result["dry_run"]:
        print(
            f"被引用的文件 {result['referenced']} 个；" f"发现孤儿 {result['orphans']} 个（未删除）"
        )
        for name in result["files"][:20]:
            print(f"  {name}")
        if result["orphans"] > 20:
            print(f"  …另有 {result['orphans'] - 20} 个未列出")
        if result["orphans"]:
            print("确认无误后加 --force 真删。")
        return 0

    print(f"已删除 {result['removed']} / {result['orphans']} 个孤儿文件")
    return 0


async def cmd_rebuild_search(db: AsyncSession, args: argparse.Namespace) -> int:
    """全量重建搜索索引。

    文档原先要求用 cron + ``Cookie: qingci_session=...`` 调 ``/api/search/rebuild``，
    但 Session 只有 7 天有效期，cron 很快就会 401。放到 CLI 里用数据库直连，
    再也不用维护一个会话 Cookie。
    """
    from app.modules.search import service as search_service

    if args.if_missing:
        status = await search_service.status()
        if not status.get("available"):
            print("搜索服务尚未就绪", file=sys.stderr)
            return 1
        if {"posts", "questions", "shares"} <= set(status["indexes"]):
            print("已有搜索索引，跳过初始化")
            return 0
    result = await search_service.rebuild(db)
    documents: dict[str, int] = result.get("documents") or {}
    detail = "、".join(f"{name} {count} 条" for name, count in documents.items())
    print(f"索引重建完成：{detail or '无文档'}")
    return 0


async def cmd_purge_sessions(db: AsyncSession, args: argparse.Namespace) -> int:
    """清理已过期的登录会话与临时认证挑战（``purge_expired_sessions`` 此前是从未调用的死代码）。"""
    now = utc_now_naive()
    min_created_at = now - timedelta(days=settings.SESSION_MAX_AGE_DAYS)
    count = await repo.purge_expired_sessions(db, now, min_created_at=min_created_at)
    pending_count = await repo.purge_expired_pending_tokens(db, now)
    challenge_count = await repo.purge_expired_passkey_challenges(db, now)
    await db.commit()
    print(
        f"已清理 {count} 个过期会话、{pending_count} 个过期 2FA 令牌、{challenge_count} 个过期 Passkey 挑战"
    )
    return 0


async def cmd_purge_snapshots(db: AsyncSession, args: argparse.Namespace) -> int:
    """删除超过保留期的考生抓拍。

    对应规划书 11.11 向考生承诺的「考试结束后 30 天内自动删除」。
    建议在 1Panel 里配成每天执行一次的计划任务。
    保留天数默认取 ``SNAPSHOT_RETAIN_DAYS``，避免 CLI 与配置两处维护同一个数字。
    """
    days = int(args.days) if args.days is not None else settings.SNAPSHOT_RETAIN_DAYS
    if days < 0:
        print("保留天数不能为负", file=sys.stderr)
        return 2

    result = await proctor_service.purge_expired_snapshots(db, days=days)
    print(
        f"已清理 {days} 天前的抓拍："
        f"{result['snapshots']} 条记录、{result['files']} 个文件、"
        f"释放 {format_size(result['bytes'])}"
    )
    if result["skipped"]:
        print(
            f"注意：{result['skipped']} 个文件删除失败（可能被占用），记录已保留，下次运行会重试",
            file=sys.stderr,
        )
    return 0


async def cmd_notify_todo_due(db: AsyncSession, args: argparse.Namespace) -> int:
    """发送今日到期 / 已逾期的待办摘要邮件（配合 1Panel 每日计划任务）。

    项目无后台调度器（见 plan.md 附录 D18），到点提醒由外部的计划任务
    每天早晨调用本命令实现——与 purge-snapshots 同一模式。
    SMTP 未配置或今天没有到期项时静默结束（返回 0，不给计划任务报错）。
    """
    sent = await notify_service.send_todo_digest(db, tz_offset_minutes=int(args.tz_offset))
    if not sent:
        print("没有需要发送的待办摘要（无到期项或邮件通知未配置）")
        return 0
    print("待办摘要邮件已发送")
    return 0


def build_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(prog="app.cli", description="qingci-web 运维命令")
    sub = parser.add_subparsers(dest="command", required=True)

    def add(name: str, help_text: str, handler: Any) -> argparse.ArgumentParser:
        item = sub.add_parser(name, help=help_text)
        item.add_argument("--username", default=None, help="账号名；单账号体系可省略")
        item.set_defaults(handler=handler)
        return item

    add("status", "查看账号状态", cmd_status)
    add("unlock", "解除登录失败锁定", cmd_unlock)
    reset = add("reset-password", "重置密码（同时解锁并作废全部会话）", cmd_reset_password)
    reset.add_argument(
        "--stdin",
        action="store_true",
        help="从标准输入读密码，便于脚本；默认交互式输入（避免密码进入 shell 历史）",
    )

    # 不套 add()：它会给所有子命令加 --username，而清理抓拍与账号无关
    purge = sub.add_parser(
        "purge-snapshots",
        help="删除超过保留期的考生抓拍（磁盘文件 + 数据库记录）",
    )
    purge.add_argument(
        "--days",
        type=int,
        default=None,
        help="保留天数；不填则用 SNAPSHOT_RETAIN_DAYS（默认 30，与知情同意文案一致）",
    )
    purge.set_defaults(handler=cmd_purge_snapshots)

    sessions = sub.add_parser(
        "purge-sessions",
        help="清理已过期的登录会话（建议并入每日计划任务）",
    )
    sessions.set_defaults(handler=cmd_purge_sessions)

    rebuild = sub.add_parser(
        "rebuild-search",
        help="全量重建搜索索引（替代 cron 调 /api/search/rebuild 的旧做法）",
    )
    rebuild.add_argument("--if-missing", action="store_true", help="已有全部索引时跳过重建")
    rebuild.set_defaults(handler=cmd_rebuild_search)

    orphans = sub.add_parser(
        "purge-orphans",
        help="巡检 uploads/ 下的孤儿文件（默认只报告，--force 才真删）",
    )
    orphans.add_argument(
        "--force",
        action="store_true",
        help="真正删除；不加时只列出待删文件，便于先核对",
    )
    orphans.set_defaults(handler=cmd_purge_orphans)

    notify = sub.add_parser(
        "notify-todo-due",
        help="发送今日到期 / 已逾期的待办摘要邮件（配合每日计划任务）",
    )
    notify.add_argument(
        "--tz-offset",
        type=int,
        default=-480,
        help="客户端时区偏移（UTC 减本地的分钟数，东八区 -480）",
    )
    notify.set_defaults(handler=cmd_notify_todo_due)
    return parser


async def run(
    argv: list[str] | None = None, *, session_factory: SessionFactory | None = None
) -> int:
    """异步入口。

    ``session_factory`` 可注入是为了让测试能传一个 NullPool 的会话工厂——
    应用默认的全局引擎带连接池，而 ``asyncio.run`` 每次都会新建事件循环，
    池里的连接是上一个循环创建的，直接复用会抛
    ``got Future attached to a different loop``。
    """
    args = build_parser().parse_args(argv)
    factory = session_factory or SessionLocal
    try:
        async with factory() as db:
            return int(await args.handler(db, args))
    finally:
        await close_search_provider()
        # 注入了外部工厂（测试的 NullPool）时不动全局引擎，避免误关别人的连接池
        if session_factory is None:
            await dispose_engine()


def main(argv: list[str] | None = None) -> int:
    return asyncio.run(run(argv))


if __name__ == "__main__":
    raise SystemExit(main())
