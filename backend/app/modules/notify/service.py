"""邮件通知（SMTP，可选功能）。

事件挂点（规划书十八章扩展方向「Webhook 通知」的邮件实现）：

1. **答卷提交**：提交接口在 ``BackgroundTasks`` 里发一封通知——
   ``NOTIFY_EXAM_SUBMIT`` 默认**关**，班级规模下每人一封容易扰民；
2. **待办到期摘要**：项目无后台调度器（见 D18），由 1Panel 计划任务每日
   早晨调用 ``python -m app.cli notify-todo-due``，与 ``purge-snapshots``
   同一模式。

设计约束：**通知绝不影响主流程**——发送失败只记日志、全部入口吞异常；
SMTP 用 stdlib ``smtplib``（不引依赖），经 ``asyncio.to_thread`` 发送，
阻塞不进事件循环。
"""

from __future__ import annotations

import asyncio
import smtplib
import ssl
from datetime import timedelta
from email.header import Header
from email.mime.text import MIMEText
from email.utils import formataddr

from loguru import logger
from sqlalchemy import select
from sqlalchemy.ext.asyncio import AsyncSession

from app.core.config import settings
from app.core.utils import client_day_bounds, utc_now_naive


def _build_message(subject: str, body: str) -> MIMEText:
    message = MIMEText(body, "plain", "utf-8")
    message["Subject"] = str(Header(subject, "utf-8"))
    message["From"] = formataddr((str(Header(settings.APP_NAME, "utf-8")), settings.smtp_from))
    message["To"] = settings.NOTIFY_EMAIL
    return message


def _send_via_smtp(message: MIMEText) -> None:
    """同步发送。465 走隐式 SSL，其余端口按 STARTTLS 处理。

    两个分支都必须显式传 ``context``：``smtplib`` 在未给 context 时沿用
    ``ssl._create_stdlib_context()``，默认 **不校验证书链与主机名**，
    等于把邮箱授权码和通知内容暴露给中间人。
    """
    timeout = 15
    context = ssl.create_default_context()
    if settings.SMTP_PORT == 465:
        with smtplib.SMTP_SSL(
            settings.SMTP_HOST, settings.SMTP_PORT, timeout=timeout, context=context
        ) as client:
            client.login(settings.SMTP_USER, settings.SMTP_PASSWORD)
            client.send_message(message)
    else:
        with smtplib.SMTP(settings.SMTP_HOST, settings.SMTP_PORT, timeout=timeout) as client:
            client.starttls(context=context)
            client.login(settings.SMTP_USER, settings.SMTP_PASSWORD)
            client.send_message(message)


async def send_email(subject: str, body: str) -> bool:
    """发送通知邮件。**任何失败都不抛出**，返回是否成功。"""
    if not settings.smtp_ready:
        logger.warning("邮件通知未配置（SMTP_*/NOTIFY_EMAIL 缺失），跳过发送：{}", subject)
        return False
    try:
        await asyncio.to_thread(_send_via_smtp, _build_message(subject, body))
        return True
    except Exception as exc:  # 通知失败绝不拖垮业务流程
        logger.error("邮件通知发送失败（subject={}）：{}", subject, exc)
        return False


async def send_exam_submitted(
    *,
    title: str,
    name: str,
    student_no: str,
    total_score: float,
    submitted_at: str | None,
) -> bool:
    """答卷提交通知。受 ``NOTIFY_EXAM_SUBMIT`` 开关控制（默认关）。"""
    if not settings.NOTIFY_EXAM_SUBMIT:
        return False
    subject = f"[{settings.APP_NAME}] {title}：{name} 已交卷"
    body = (
        f"{title} 有一份新答卷：\n\n"
        f"- 姓名：{name}\n"
        f"- 学号：{student_no}\n"
        f"- 总分：{total_score}（含待人工评判的题目时为暂定分）\n"
        f"- 提交时间：{submitted_at or '—'}\n\n"
        "后台 → 对应考试 → 成绩 查看详情。"
    )
    return await send_email(subject, body)


async def exam_submitted_task(
    *, title: str, name: str, student_no: str, total_score: float, submitted_at: str | None
) -> None:
    """供 ``BackgroundTasks`` 调用的异步入口。

    ``send_email`` 内部已通过 ``asyncio.to_thread`` 执行阻塞 SMTP 并吞掉全部异常，
    直接 await 即可，不再用 ``asyncio.run`` 另起事件循环。
    """
    await send_exam_submitted(
        title=title,
        name=name,
        student_no=student_no,
        total_score=total_score,
        submitted_at=submitted_at,
    )


async def send_todo_digest(db: AsyncSession, *, tz_offset_minutes: int = -480) -> bool:
    """今日到期 + 已逾期的待办摘要。没有任何到期项就不发。

    项目无后台调度器：由 1Panel 计划任务每日早晨调用
    ``python -m app.cli notify-todo-due``。
    """
    if not settings.smtp_ready:
        logger.warning("邮件通知未配置，跳过待办摘要")
        return False

    from app.modules.workspace.models import Todo, TodoStatus

    _, day_end = client_day_bounds(tz_offset_minutes)
    rows = (
        (
            await db.execute(
                select(Todo)
                .where(
                    Todo.status == int(TodoStatus.PENDING),
                    Todo.due_at.is_not(None),
                    Todo.due_at < day_end,
                )
                .order_by(Todo.due_at)
            )
        )
        .scalars()
        .all()
    )
    if not rows:
        return False

    now = utc_now_naive()
    overdue = 0
    lines: list[str] = []
    for item in rows:
        if item.due_at is None:
            continue
        # tz_offset_minutes 是「UTC 减本地」的分钟数（JS 口径），东八区为 -480
        local_due = item.due_at - timedelta(minutes=tz_offset_minutes)
        is_overdue = item.due_at < now
        overdue += int(is_overdue)
        marker = "已逾期" if is_overdue else "今日到期"
        lines.append(f"- [{marker}] {item.title}（{local_due:%m-%d %H:%M}）")

    subject = f"[{settings.APP_NAME}] 待办提醒：今日到期 {len(rows) - overdue} · 已逾期 {overdue}"
    body = "以下是今天需要关注的待办：\n\n" + "\n".join(lines) + "\n\n—— qingci-web 每日摘要"
    return await send_email(subject, body)
