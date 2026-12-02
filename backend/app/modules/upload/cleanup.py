"""上传文件的引用统计与孤儿清理（规划书 196 行）。

规划书要求「内容删除时清理关联图片」与「每周巡检清理孤儿文件」——这里是两者的共同基础：
一份「全站到底引用了哪些图片」的权威清单。

⚠️ **`proctor/` 目录被排除**：考试抓拍有独立的 30 天保留策略（`cli purge-snapshots`），
不参与这里的孤儿判定，否则两套策略会互相打架。

⚠️ **文件操作一律走 `asyncio.to_thread`**：`ruff` 的 `ASYNC240` 会拦 async 函数里的
`pathlib` / `os.path` 阻塞调用，而这些操作也确实会卡住事件循环（考试模块同样这么写）。

⚠️ **「删除内容时清理」必须在 `commit()` 之后调用**：否则待删的那条内容自己仍算
「引用者」，结果一个文件都删不掉。
"""

from __future__ import annotations

import asyncio
import re
import time
from collections.abc import Iterable
from pathlib import Path
from typing import Any

from loguru import logger
from sqlalchemy import select
from sqlalchemy.ext.asyncio import AsyncSession

from app.core.config import settings

UPLOAD_URL_PREFIX = "/uploads/"
PROCTOR_DIR = "proctor"
THUMB_SUFFIX = "_thumb.webp"
#: 新文件的宽限期（小时）。编辑器里刚上传、正文尚未保存的图片不能被判成孤儿。
ORPHAN_GRACE_HOURS = 24

#: 正文里出现的站内上传 URL。字符类里排除 `)` `]` `"` `'` 与空白，
#: 这样 Markdown 的 `![](/uploads/a.webp)` 与 JSON 里的字符串都能正确截断。
_UPLOAD_URL_RE = re.compile(r"/uploads/[^\s\"')\]]+")


def url_to_relative(url: str | None) -> str | None:
    """``/uploads/a/b.webp`` → ``a/b.webp``；不是合法站内非监考路径返回 ``None``。"""
    if not url or not url.startswith(UPLOAD_URL_PREFIX):
        return None
    relative = url[len(UPLOAD_URL_PREFIX) :]
    if not relative or "\\" in relative or relative.startswith("/"):
        return None
    parts = [part for part in relative.split("/") if part]
    if not parts or ".." in parts or "." in parts:
        return None
    normalized = "/".join(parts)
    if normalized == PROCTOR_DIR or normalized.startswith(f"{PROCTOR_DIR}/"):
        return None
    return normalized


def collect_urls_from(*values: Any) -> set[str]:
    """从任意嵌套值里捞出站内上传 URL。

    覆盖三种形态：单个 URL 字符串（封面）、Markdown 正文（`![](url)` 与裸 URL）、
    JSON 数组（动态配图、首屏图）。
    """
    found: set[str] = set()

    def walk(value: Any) -> None:
        if isinstance(value, str):
            found.update(_UPLOAD_URL_RE.findall(value))
        elif isinstance(value, list | tuple | set):
            for item in value:
                walk(item)
        elif isinstance(value, dict):
            for item in value.values():
                walk(item)

    for value in values:
        walk(value)
    return found


async def collect_referenced(db: AsyncSession) -> set[str]:
    """全站被引用的上传文件（相对 ``uploads/`` 的路径集合）。

    扫描范围：文章封面与正文、动态配图**与动态正文**、笔记正文、站点配置
    （图标 / 首屏图 / 备案图标 / **主题背景图** / 关于页正文）、题目（题干 / 选项 /
    解析）。**考试抓拍不在此列**，它有独立策略。
    """
    # 延迟导入：这些模块的业务层会反向依赖本模块（删除时调清理），
    # 放在函数内可彻底避免循环导入。
    from app.modules.blog.models import Post
    from app.modules.exam.models import ExamQuestion
    from app.modules.home.models import SiteConfig
    from app.modules.share.models import Share
    from app.modules.workspace.models import Note

    referenced: set[str] = set()

    def absorb(*values: Any) -> None:
        for url in collect_urls_from(*values):
            relative = url_to_relative(url)
            if relative:
                referenced.add(relative)

    # 三张正文表都**流式**读：`execute().all()` 会把全站文章的 LONGTEXT 一次性
    # 搬进内存，几百篇就是几十 MB，几千篇直接顶到 worker 的内存上限。
    # `stream()` 逐行回读，峰值只跟单篇大小有关。
    async for cover, content in await db.stream(select(Post.cover, Post.content)):
        absorb(cover, content)

    # 动态与笔记的**正文**里也可能插图（博客编辑器与笔记编辑器共用富文本）。
    # 早期只扫了动态的 images 列，正文插图会被判成孤儿直接删掉。
    async for images, content in await db.stream(select(Share.images, Share.content)):
        absorb(images, content)

    async for (content,) in await db.stream(select(Note.content)):
        absorb(content)

    config = (await db.execute(select(SiteConfig))).scalars().first()
    if config is not None:
        # theme 里的 background_image 是上传的背景图 URL——漏掉它，每周巡检会把
        # 背景图当孤儿删掉（Ctrl+强刷绕过浏览器缓存后就是 404，「背景丢失」）
        absorb(
            config.favicon,
            config.hero_images,
            config.police_icon,
            config.theme,
            config.about_content,
        )

    for stem, options, analysis in (
        await db.execute(select(ExamQuestion.stem, ExamQuestion.options, ExamQuestion.analysis))
    ).all():
        absorb(stem, options, analysis)

    return referenced


def _is_ignored(path: Path) -> bool:
    """隐藏文件与 `.gitkeep` 之类的占位文件不参与孤儿判定（删了会破坏目录结构）。"""
    name = path.name
    return name.startswith(".")


def iter_proctor_files() -> list[Path]:
    """``uploads/proctor/`` 下的所有文件。

    与 :func:`iter_upload_files` 正好互补：一个是「除抓拍外的全部」，
    一个是「只有抓拍」。测试需要断言「抓拍目录里一张都没多出来」时用它。
    """
    root = settings.upload_path / PROCTOR_DIR
    if not root.is_dir():
        return []
    return [path for path in root.rglob("*") if path.is_file()]


def iter_upload_files() -> list[Path]:
    """``uploads/`` 下所有文件，**排除 ``proctor/``**（独立保留策略）与隐藏文件。"""
    root = settings.upload_path
    if not root.is_dir():
        return []
    proctor = (root / PROCTOR_DIR).resolve()

    files: list[Path] = []
    for path in root.rglob("*"):
        if not path.is_file() or _is_ignored(path):
            continue
        if path.resolve().is_relative_to(proctor):
            continue
        files.append(path)
    return files


def expand_with_thumbs(relatives: Iterable[str]) -> set[str]:
    """把「被引用的主图」扩展成「主图 + 它的缩略图」。

    缩略图是上传时派生出来的（`xxx.webp` → `xxx_thumb.webp`），正文只引用主图；
    主图还在，缩略图就不该被判成孤儿。
    """
    expanded = set(relatives)
    for relative in relatives:
        if relative.endswith(".webp"):
            expanded.add(relative[: -len(".webp")] + THUMB_SUFFIX)
    return expanded


def _remove_files(paths: Iterable[Path]) -> list[str]:
    """同步删除（由 `asyncio.to_thread` 调用）。删不掉的记日志跳过，不中断整批。"""
    root = settings.upload_path.resolve()
    proctor_root = (root / PROCTOR_DIR).resolve()
    removed: list[str] = []
    for path in paths:
        try:
            resolved = path.resolve()
            if not resolved.is_relative_to(root) or resolved.is_relative_to(proctor_root):
                logger.warning("拒绝删除越界或受保护上传路径 {}", path)
                continue
            resolved.unlink()
            removed.append(resolved.relative_to(root).as_posix())
        except OSError as exc:
            logger.warning("删除上传文件失败 {}: {}", path, exc)
    return removed


def _scan_orphans(protected: set[str]) -> list[str]:
    """同步扫描（由 `asyncio.to_thread` 调用）：未被引用且已过宽限期的文件。

    新上传的文件有 24 小时宽限期：编辑器里刚传上去、正文还没保存的图片在数据库
    里当然没有引用，若清理任务正好撞上就会被删掉，用户一保存就是一片 404。
    """
    root = settings.upload_path
    cutoff = time.time() - ORPHAN_GRACE_HOURS * 3600
    orphans: list[str] = []
    for path in iter_upload_files():
        relative = path.relative_to(root).as_posix()
        if relative in protected:
            continue
        try:
            if path.stat().st_mtime > cutoff:
                continue
        except OSError:
            # 取不到时间就别删，宁可多留一个文件
            continue
        orphans.append(relative)
    return sorted(orphans)


async def find_orphans(db: AsyncSession) -> tuple[list[str], int]:
    """返回 ``(孤儿文件相对路径列表, 被引用的文件数)``。"""
    referenced = await collect_referenced(db)
    protected = expand_with_thumbs(referenced)
    orphans = await asyncio.to_thread(_scan_orphans, protected)
    return orphans, len(referenced)


async def purge_orphans(db: AsyncSession, *, dry_run: bool = True) -> dict[str, Any]:
    """巡检并（可选）删除孤儿文件。

    **默认只报告不删**：孤儿判定依赖「引用来源扫描得够全」，漏扫一处就会误删。
    真删要显式传 ``dry_run=False``（CLI 的 ``--force``）。
    """
    orphans, referenced_count = await find_orphans(db)

    removed: list[str] = []
    if not dry_run and orphans:
        removed = await asyncio.to_thread(
            _remove_files, [settings.upload_path / name for name in orphans]
        )

    return {
        "referenced": referenced_count,
        "orphans": len(orphans),
        "removed": len(removed),
        "dry_run": dry_run,
        "files": orphans,
    }


async def remove_unreferenced(db: AsyncSession, urls: Iterable[str]) -> list[str]:
    """删除这批 URL 里**已无任何引用**的文件（连它的缩略图一起）。

    供「删除文章 / 动态」调用，**必须在数据库侧 `commit()` 之后**——否则待删的
    那条内容自己还占着一个引用，会导致全都删不掉。
    """
    candidates: set[str] = set()
    for url in urls:
        relative = url_to_relative(url)
        if relative:
            candidates.add(relative)
    if not candidates:
        return []

    protected = expand_with_thumbs(await collect_referenced(db))

    targets: list[Path] = []
    for relative in sorted(candidates):
        # 主图与它的缩略图要一起判定：任一还被引用就都留着
        group = [relative]
        if relative.endswith(".webp"):
            group.append(relative[: -len(".webp")] + THUMB_SUFFIX)
        if any(name in protected for name in group):
            continue
        targets.extend(settings.upload_path / name for name in group)

    if not targets:
        return []
    return await asyncio.to_thread(_remove_files, targets)
