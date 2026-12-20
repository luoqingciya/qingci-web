"""WebDAV 全量/增量备份与恢复核心业务服务。

设计要点：
1. **零外部二进制依赖**：不依赖宿主机/容器安装 ``mysqldump``，直接通过 SQLAlchemy
   异步连接导出/导入 MySQL 业务表（JSONL + 类型保真），跨环境可移植；
2. **真正的全量 + 链式增量**：
   - 数据库按表内容 SHA-256 比对，增量包仅打包发生变化的表；
   - ``uploads/`` 目录通过 ``(size, mtime_ns)`` 快检 + SHA-256 精确比对，增量包仅打包
     新增或修改的文件，并在 ``manifest.json`` 中记录完整文件快照与删除列表；
3. **一键任意节点恢复**：选择任意全量或增量记录恢复时，自动沿 ``parent_backup_id``
   回溯整条增量链，按需从 WebDAV 拉取并合并还原数据库与上传目录，同时保留
   ``alembic_version``、``webdav_configs``、``backup_records``；
4. **异机灾备恢复**：支持扫描 WebDAV 远端目录，将远端 ``qingci_*.tar.gz`` 的清单
   同步到本地，换新服务器也能直接一键恢复；
5. **多 worker 互斥与安全保留**：通过 MySQL ``GET_LOCK('qingci_webdav_backup', 0)``
   防止并发备份/恢复，清理旧备份时保证不误删仍被保留增量所依赖的全量基线。
"""

from __future__ import annotations

import asyncio
import base64
import contextlib
import gzip
import hashlib
import io
import json
import os
import re
import secrets
import shutil
import tarfile
import tempfile
from datetime import date, datetime, time
from decimal import Decimal
from pathlib import Path
from typing import Any

from cryptography.fernet import Fernet, InvalidToken
from loguru import logger
from sqlalchemy import select, text
from sqlalchemy.ext.asyncio import AsyncSession

from app import __version__
from app.core.config import settings
from app.core.database import SessionLocal, engine
from app.core.errors import BizError, ErrorCode
from app.core.utils import to_iso8601, utc_now, utc_now_naive
from app.modules.backup.models import BackupRecord, WebDavConfig
from app.modules.backup.schemas import (
    BackupMode,
    BackupRecordOut,
    BackupRestoreRequest,
    WebDavConfigOut,
    WebDavConfigUpdate,
    WebDavTestRequest,
)
from app.modules.backup.webdav import WebDavClient

CONFIG_ROW_ID = 1
BACKUP_LOCK_NAME = "qingci_webdav_backup"
EXCLUDED_TABLES = frozenset({"alembic_version", "webdav_configs", "backup_records"})
_SAFE_IDENT_RE = re.compile(r"^[a-zA-Z0-9_]+$")
_BACKUP_ARCHIVE_RE = re.compile(r"^qingci_[0-9a-zA-Z_-]+\.tar\.gz$")
_BATCH_INSERT_SIZE = 200
_HASH_CHUNK_SIZE = 256 * 1024


# ---------------- 凭据加解密 ----------------


def _fernet() -> Fernet:
    return Fernet(settings.FERNET_KEY.encode("utf-8"))


def encrypt_password(plaintext: str | None) -> str | None:
    if not plaintext:
        return None
    return _fernet().encrypt(plaintext.encode("utf-8")).decode("ascii")


def decrypt_password(ciphertext: str | None) -> str:
    if not ciphertext:
        return ""
    try:
        return _fernet().decrypt(ciphertext.encode("ascii")).decode("utf-8")
    except InvalidToken as exc:
        raise BizError(ErrorCode.INTERNAL_ERROR, "WebDAV 密码无法解密，请检查 FERNET_KEY") from exc


# ---------------- JSON 类型保真编解码 ----------------


def _encode_cell(value: Any) -> Any:
    if value is None or isinstance(value, (bool, int, float, str)):
        return value
    if isinstance(value, (bytes, bytearray, memoryview)):
        raw = bytes(value)
        return {"__t__": "bytes", "v": base64.b64encode(raw).decode("ascii")}
    if isinstance(value, datetime):
        return {"__t__": "datetime", "v": value.isoformat()}
    if isinstance(value, date):
        return {"__t__": "date", "v": value.isoformat()}
    if isinstance(value, time):
        return {"__t__": "time", "v": value.isoformat()}
    if isinstance(value, Decimal):
        return {"__t__": "decimal", "v": str(value)}
    if isinstance(value, (dict, list)):
        return value
    return str(value)


def _decode_cell(value: Any) -> Any:
    if isinstance(value, dict):
        tag = value.get("__t__")
        if tag == "bytes" and isinstance(value.get("v"), str):
            return base64.b64decode(value["v"])
        if tag == "datetime" and isinstance(value.get("v"), str):
            return datetime.fromisoformat(value["v"])
        if tag == "date" and isinstance(value.get("v"), str):
            return date.fromisoformat(value["v"])
        if tag == "time" and isinstance(value.get("v"), str):
            return time.fromisoformat(value["v"])
        if tag == "decimal" and isinstance(value.get("v"), str):
            return Decimal(value["v"])
        # 原生 JSON 对象列序列化回字符串供 MySQL 写入
        return json.dumps(value, ensure_ascii=False)
    if isinstance(value, list):
        return json.dumps(value, ensure_ascii=False)
    return value


def _safe_rel_path(rel_path: str) -> str:
    """校验归档中的相对路径，防止路径穿越。"""
    normalized = rel_path.replace("\\", "/").strip("/")
    parts = [part for part in normalized.split("/") if part and part != "."]
    if not parts or any(part == ".." for part in parts):
        raise BizError(ErrorCode.PARAM_INVALID, f"备份包含非法文件路径：{rel_path}")
    return "/".join(parts)


# ---------------- 配置管理 ----------------


async def get_or_create_config(db: AsyncSession) -> WebDavConfig:
    row = await db.get(WebDavConfig, CONFIG_ROW_ID)
    if row is None:
        now = utc_now_naive()
        row = WebDavConfig(
            id=CONFIG_ROW_ID,
            enabled=False,
            url="",
            username="",
            password_encrypted=None,
            remote_dir="/qingci-backup",
            auto_interval_hours=24,
            auto_mode="incremental",
            full_every_n=7,
            retention_count=14,
            include_uploads=True,
            verify_tls=True,
            created_at=now,
            updated_at=now,
        )
        db.add(row)
        await db.commit()
        await db.refresh(row)
    return row


async def get_config(db: AsyncSession) -> WebDavConfigOut:
    row = await get_or_create_config(db)
    return WebDavConfigOut.from_orm_row(row)


async def update_config(db: AsyncSession, body: WebDavConfigUpdate) -> WebDavConfigOut:
    row = await get_or_create_config(db)
    if body.enabled and not body.url:
        raise BizError(ErrorCode.PARAM_INVALID, "启用自动备份前请先填写 WebDAV 地址")

    row.enabled = body.enabled
    row.url = body.url
    row.username = body.username.strip()
    if body.clear_password:
        row.password_encrypted = None
    elif body.password:
        row.password_encrypted = encrypt_password(body.password)
    row.remote_dir = body.remote_dir
    row.auto_interval_hours = body.auto_interval_hours
    row.auto_mode = body.auto_mode
    row.full_every_n = body.full_every_n
    row.retention_count = body.retention_count
    row.include_uploads = body.include_uploads
    row.verify_tls = body.verify_tls
    row.updated_at = utc_now_naive()

    await db.commit()
    await db.refresh(row)
    return WebDavConfigOut.from_orm_row(row)


def _build_client_from_config(
    row: WebDavConfig,
    override: WebDavTestRequest | None = None,
) -> WebDavClient:
    url = (override.url if override and override.url is not None else row.url).strip()
    if not url:
        raise BizError(ErrorCode.PARAM_INVALID, "请先配置 WebDAV 地址")
    remote_dir = (
        override.remote_dir if override and override.remote_dir is not None else row.remote_dir
    )
    username = (
        override.username if override and override.username is not None else row.username
    ).strip()
    if override and override.password:
        password = override.password
    else:
        password = decrypt_password(row.password_encrypted)
    verify_tls = (
        override.verify_tls if override and override.verify_tls is not None else row.verify_tls
    )
    return WebDavClient(
        base_url=url,
        remote_dir=remote_dir,
        username=username,
        password=password,
        verify_tls=verify_tls,
    )


async def test_connection(db: AsyncSession, body: WebDavTestRequest) -> dict[str, object]:
    row = await get_or_create_config(db)
    client = _build_client_from_config(row, override=body)
    return await client.test_connection()


# ---------------- 备份列表与依赖链 ----------------


def _build_record_outputs(rows: list[BackupRecord]) -> list[BackupRecordOut]:
    by_id = {row.backup_id: row for row in rows}
    children_count: dict[str, int] = {}

    def calc_depth(rec: BackupRecord) -> int:
        depth = 1
        cur = rec
        visited = {cur.backup_id}
        while cur.parent_backup_id and cur.parent_backup_id in by_id:
            if cur.parent_backup_id in visited:
                break
            parent = cur.parent_backup_id
            children_count[parent] = children_count.get(parent, 0) + 1
            visited.add(parent)
            cur = by_id[cur.parent_backup_id]
            depth += 1
        return depth

    # 级联删除包含间接后代，提示数量必须和实际删除范围一致。
    depths = {r.backup_id: calc_depth(r) for r in rows}
    result: list[BackupRecordOut] = []
    for row in rows:
        result.append(
            BackupRecordOut(
                id=row.id,
                backup_id=row.backup_id,
                mode=row.mode,
                trigger=row.trigger,
                status=row.status,
                filename=row.filename,
                base_backup_id=row.base_backup_id,
                parent_backup_id=row.parent_backup_id,
                size_bytes=row.size_bytes,
                db_tables_total=row.db_tables_total,
                db_tables_changed=row.db_tables_changed,
                files_total=row.files_total,
                files_changed=row.files_changed,
                files_deleted=row.files_deleted,
                app_version=row.app_version,
                alembic_revision=row.alembic_revision,
                error_message=row.error_message,
                created_at=to_iso8601(row.created_at) or "",
                chain_depth=depths[row.backup_id],
                dependents_count=children_count.get(row.backup_id, 0),
            )
        )
    return result


async def list_records(db: AsyncSession) -> list[BackupRecordOut]:
    stmt = select(BackupRecord).order_by(BackupRecord.created_at.desc(), BackupRecord.id.desc())
    rows = list((await db.execute(stmt)).scalars().all())
    return _build_record_outputs(rows)


async def get_status_summary(db: AsyncSession) -> dict[str, Any]:
    cfg = await get_or_create_config(db)
    records = await list_records(db)
    success_records = [r for r in records if r.status == "success"]
    total_bytes = sum(r.size_bytes for r in success_records)
    latest = success_records[0] if success_records else None
    return {
        "config": WebDavConfigOut.from_orm_row(cfg).model_dump(),
        "total_backups": len(success_records),
        "total_bytes": total_bytes,
        "latest_backup": latest.model_dump() if latest else None,
        "records": [r.model_dump() for r in records],
    }


# ---------------- 数据库快照导出与导入 ----------------


async def _list_business_tables(db: AsyncSession) -> list[str]:
    stmt = text("""
        SELECT TABLE_NAME
        FROM information_schema.TABLES
        WHERE TABLE_SCHEMA = DATABASE() AND TABLE_TYPE = 'BASE TABLE'
        ORDER BY TABLE_NAME ASC
        """)
    names = [str(r[0]) for r in (await db.execute(stmt)).all()]
    return [n for n in names if _SAFE_IDENT_RE.match(n) and n not in EXCLUDED_TABLES]


async def _get_alembic_revision(db: AsyncSession) -> str:
    try:
        val = (await db.execute(text("SELECT version_num FROM alembic_version LIMIT 1"))).scalar()
        return str(val or "")
    except Exception:
        return ""


async def _dump_table_jsonl(db: AsyncSession, table_name: str) -> tuple[bytes, int, str]:
    """将单张表导出为 UTF-8 JSONL 字节流，返回 ``(jsonl_bytes, row_count, sha256)``。"""
    result = await db.execute(text(f"SELECT * FROM `{table_name}`"))
    columns = list(result.keys())
    buf = io.BytesIO()
    count = 0
    for row in result.fetchall():
        record = {col: _encode_cell(val) for col, val in zip(columns, row, strict=True)}
        line = json.dumps(record, separators=(",", ":"), ensure_ascii=False, sort_keys=True)
        buf.write(line.encode("utf-8"))
        buf.write(b"\n")
        count += 1
    raw = buf.getvalue()
    digest = hashlib.sha256(raw).hexdigest()
    return raw, count, digest


def _scan_uploads_dir(
    upload_root: Path,
    prev_files: dict[str, dict[str, Any]],
) -> dict[str, dict[str, Any]]:
    """扫描上传目录，利用 ``(size, mtime_ns)`` 加速增量哈希计算。"""
    snapshot: dict[str, dict[str, Any]] = {}
    if not upload_root.exists():
        return snapshot

    for root_str, dirnames, filenames in os.walk(upload_root):
        dirnames.sort()
        filenames.sort()
        root_path = Path(root_str)
        for fname in filenames:
            full_path = root_path / fname
            if full_path.is_symlink() or not full_path.is_file():
                continue
            rel_path = full_path.relative_to(upload_root).as_posix()
            st = full_path.stat()
            prev = prev_files.get(rel_path)
            if (
                prev is not None
                and int(prev.get("size", -1)) == st.st_size
                and int(prev.get("mtime_ns", -1)) == st.st_mtime_ns
                and isinstance(prev.get("sha256"), str)
            ):
                sha256_hex = prev["sha256"]
            else:
                h = hashlib.sha256()
                with full_path.open("rb") as fh:
                    while True:
                        chunk = fh.read(_HASH_CHUNK_SIZE)
                        if not chunk:
                            break
                        h.update(chunk)
                sha256_hex = h.hexdigest()

            snapshot[rel_path] = {
                "size": st.st_size,
                "mtime_ns": st.st_mtime_ns,
                "sha256": sha256_hex,
            }
    return snapshot


def _add_bytes_to_tar(tar: tarfile.TarFile, arcname: str, payload: bytes) -> None:
    info = tarfile.TarInfo(name=arcname)
    info.size = len(payload)
    tar.addfile(info, io.BytesIO(payload))


def _resolve_chain(
    target: BackupRecord,
    records_by_id: dict[str, BackupRecord],
) -> list[BackupRecord]:
    """回溯 ``target`` 所属的完整恢复链：``[base_full, inc1, ..., target]``。"""
    chain: list[BackupRecord] = []
    visited: set[str] = set()
    cur: BackupRecord | None = target
    while cur is not None:
        if cur.backup_id in visited:
            raise BizError(ErrorCode.INTERNAL_ERROR, "备份增量链存在循环引用，无法恢复")
        visited.add(cur.backup_id)
        chain.append(cur)
        if cur.mode == "full":
            break
        if not cur.parent_backup_id:
            raise BizError(
                ErrorCode.RESOURCE_NOT_FOUND,
                f"增量备份 {cur.backup_id} 缺少父备份引用，无法恢复",
            )
        parent = records_by_id.get(cur.parent_backup_id)
        if parent is None:
            raise BizError(
                ErrorCode.RESOURCE_NOT_FOUND,
                f"增量链缺失前置备份 {cur.parent_backup_id}，请先点击「同步远端备份」检查",
            )
        cur = parent

    chain.reverse()
    if not chain or chain[0].mode != "full":
        raise BizError(ErrorCode.RESOURCE_NOT_FOUND, "未找到该增量备份对应的全量基线，无法恢复")
    return chain


# ---------------- 执行备份 ----------------


async def _latest_success_record(db: AsyncSession) -> BackupRecord | None:
    stmt = (
        select(BackupRecord)
        .where(BackupRecord.status == "success")
        .order_by(BackupRecord.created_at.desc(), BackupRecord.id.desc())
        .limit(1)
    )
    return (await db.execute(stmt)).scalar_one_or_none()


async def _count_incrementals_since_full(db: AsyncSession, latest: BackupRecord | None) -> int:
    if latest is None:
        return 0
    if latest.mode == "full":
        return 0
    stmt = select(BackupRecord).where(BackupRecord.status == "success")
    rows = {r.backup_id: r for r in (await db.execute(stmt)).scalars().all()}
    count = 0
    cur: BackupRecord | None = latest
    visited: set[str] = set()
    while cur is not None and cur.mode == "incremental":
        if cur.backup_id in visited:
            break
        visited.add(cur.backup_id)
        count += 1
        cur = rows.get(cur.parent_backup_id) if cur.parent_backup_id else None
    return count


async def run_backup(
    *,
    requested_mode: BackupMode | None = None,
    trigger: str = "manual",
    include_uploads: bool | None = None,
) -> dict[str, Any]:
    """执行一次 WebDAV 全量或增量备份（多 worker 互斥）。"""
    async with engine.connect() as lock_conn:
        got_lock = (
            await lock_conn.execute(
                text("SELECT GET_LOCK(:name, 0)"),
                {"name": BACKUP_LOCK_NAME},
            )
        ).scalar()
        if got_lock != 1:
            raise BizError(ErrorCode.RATE_LIMITED, "已有备份或恢复任务正在执行，请稍后再试")

        try:
            return await _run_backup_locked(
                requested_mode=requested_mode,
                trigger=trigger,
                include_uploads=include_uploads,
            )
        finally:
            with contextlib.suppress(Exception):
                await lock_conn.execute(
                    text("SELECT RELEASE_LOCK(:name)"),
                    {"name": BACKUP_LOCK_NAME},
                )


async def _run_backup_locked(
    *,
    requested_mode: BackupMode | None,
    trigger: str,
    include_uploads: bool | None,
) -> dict[str, Any]:
    async with SessionLocal() as db:
        cfg = await get_or_create_config(db)
        client = _build_client_from_config(cfg)
        use_uploads = cfg.include_uploads if include_uploads is None else include_uploads
        latest = await _latest_success_record(db)

        # 决定实际执行模式：
        # 1. 无历史成功备份，或父备份缺少 manifest → 自动转为 full；
        # 2. 自动调度模式下，若连续增量达到 full_every_n → 自动切为 full；
        desired_mode: BackupMode = requested_mode or (
            "full" if cfg.auto_mode == "full" else "incremental"
        )
        parent_record: BackupRecord | None = None
        parent_manifest: dict[str, Any] | None = None

        if desired_mode == "incremental" and latest is not None and latest.manifest_json:
            inc_count = await _count_incrementals_since_full(db, latest)
            if trigger == "auto" and inc_count >= cfg.full_every_n:
                effective_mode: BackupMode = "full"
            else:
                effective_mode = "incremental"
                parent_record = latest
                parent_manifest = json.loads(latest.manifest_json)
        else:
            effective_mode = "full"

        now_utc = utc_now()
        now_naive = utc_now_naive()
        suffix = "full" if effective_mode == "full" else "inc"
        backup_id = f"{now_utc.strftime('%Y%m%d_%H%M%S')}_{suffix}"
        # 避免同秒内重复冲突
        exists = (
            await db.execute(select(BackupRecord.id).where(BackupRecord.backup_id == backup_id))
        ).scalar_one_or_none()
        if exists is not None:
            backup_id = f"{backup_id}_{secrets.token_hex(2)}"
        filename = f"qingci_{backup_id}.tar.gz"

        base_backup_id: str | None = None
        parent_backup_id: str | None = None
        if effective_mode == "incremental" and parent_record is not None:
            parent_backup_id = parent_record.backup_id
            base_backup_id = (
                parent_record.backup_id
                if parent_record.mode == "full"
                else parent_record.base_backup_id
            )

        try:
            # 1. 导出数据库表
            tables = await _list_business_tables(db)
            alembic_rev = await _get_alembic_revision(db)
            prev_db_tables: dict[str, Any] = (
                parent_manifest.get("db_tables", {}) if parent_manifest else {}
            )

            db_tables_meta: dict[str, dict[str, Any]] = {}
            changed_tables_payload: dict[str, bytes] = {}

            for tbl in tables:
                raw_jsonl, row_count, sha256_hex = await _dump_table_jsonl(db, tbl)
                prev_meta = prev_db_tables.get(tbl)
                is_changed = (
                    effective_mode == "full"
                    or prev_meta is None
                    or prev_meta.get("sha256") != sha256_hex
                )
                db_tables_meta[tbl] = {
                    "rows": row_count,
                    "sha256": sha256_hex,
                    "changed": is_changed,
                }
                if is_changed:
                    changed_tables_payload[tbl] = gzip.compress(raw_jsonl, compresslevel=6, mtime=0)

            # 2. 扫描上传目录
            prev_files: dict[str, dict[str, Any]] = (
                parent_manifest.get("files", {}) if parent_manifest else {}
            )
            upload_root = settings.upload_path
            files_snapshot = _scan_uploads_dir(upload_root, prev_files) if use_uploads else {}

            if effective_mode == "full":
                files_changed = sorted(files_snapshot.keys())
                files_deleted: list[str] = []
            else:
                files_changed = sorted(
                    rel
                    for rel, meta in files_snapshot.items()
                    if rel not in prev_files or prev_files[rel].get("sha256") != meta["sha256"]
                )
                files_deleted = sorted(rel for rel in prev_files if rel not in files_snapshot)

            manifest: dict[str, Any] = {
                "format_version": 1,
                "backup_id": backup_id,
                "mode": effective_mode,
                "base_backup_id": base_backup_id,
                "parent_backup_id": parent_backup_id,
                "created_at": to_iso8601(now_utc),
                "app_version": __version__,
                "alembic_revision": alembic_rev,
                "include_uploads": use_uploads,
                "db_tables": db_tables_meta,
                "files": files_snapshot,
                "files_changed": files_changed,
                "files_deleted": files_deleted,
            }
            manifest_bytes = json.dumps(manifest, separators=(",", ":"), ensure_ascii=False).encode(
                "utf-8"
            )

            # 3. 打成 .tar.gz（manifest.json 放首位，便于远端快速扫描清单）
            with tempfile.TemporaryDirectory(prefix="qingci_backup_") as tmp_dir:
                archive_path = Path(tmp_dir) / filename
                with tarfile.open(archive_path, "w:gz", compresslevel=6) as tar:
                    _add_bytes_to_tar(tar, "manifest.json", manifest_bytes)
                    for tbl, gz_bytes in changed_tables_payload.items():
                        _add_bytes_to_tar(tar, f"db/{tbl}.jsonl.gz", gz_bytes)
                    if use_uploads:
                        for rel in files_changed:
                            src = upload_root / rel
                            if src.is_file():
                                tar.add(src, arcname=f"files/{rel}", recursive=False)

                archive_size = archive_path.stat().st_size

                # 4. 流式上传到 WebDAV
                await client.upload_file(filename, archive_path)

            record = BackupRecord(
                backup_id=backup_id,
                mode=effective_mode,
                trigger=trigger,
                status="success",
                filename=filename,
                base_backup_id=base_backup_id,
                parent_backup_id=parent_backup_id,
                size_bytes=archive_size,
                db_tables_total=len(db_tables_meta),
                db_tables_changed=len(changed_tables_payload),
                files_total=len(files_snapshot),
                files_changed=len(files_changed),
                files_deleted=len(files_deleted),
                app_version=__version__,
                alembic_revision=alembic_rev,
                manifest_json=manifest_bytes.decode("utf-8"),
                error_message=None,
                created_at=now_naive,
            )
            db.add(record)
            cfg.last_backup_at = now_naive
            cfg.last_error = None
            cfg.updated_at = now_naive
            await db.commit()
            await db.refresh(record)

            # 5. 自动保留策略清理（失败不影响本次备份成功）
            pruned = 0
            try:
                pruned = await _prune_old_backups(db, client, cfg.retention_count)
            except Exception as exc:
                logger.warning("清理过期 WebDAV 备份异常（已跳过）: {}", exc)

            logger.info(
                "WebDAV {} 备份完成 ({}) | id={} 大小={}B 变更表={}/{} 变更文件={} 删除文件={} 清理旧包={}",
                effective_mode,
                trigger,
                backup_id,
                archive_size,
                len(changed_tables_payload),
                len(db_tables_meta),
                len(files_changed),
                len(files_deleted),
                pruned,
            )
            records = await list_records(db)
            out = next((r for r in records if r.backup_id == backup_id), None)
            return {
                "record": out.model_dump() if out else {"backup_id": backup_id},
                "pruned_count": pruned,
                "fallback_to_full": desired_mode == "incremental" and effective_mode == "full",
            }
        except Exception as exc:
            err_msg = exc.message if isinstance(exc, BizError) else str(exc)
            failed_record = BackupRecord(
                backup_id=backup_id,
                mode=effective_mode,
                trigger=trigger,
                status="failed",
                filename=filename,
                base_backup_id=base_backup_id,
                parent_backup_id=parent_backup_id,
                size_bytes=0,
                app_version=__version__,
                error_message=err_msg[:2000],
                created_at=now_naive,
            )
            db.add(failed_record)
            cfg.last_error = err_msg[:2000]
            cfg.updated_at = now_naive
            await db.commit()
            logger.warning("WebDAV 备份失败 ({}): {}", trigger, err_msg)
            raise


# ---------------- 智能保留清理 ----------------


async def _prune_old_backups(
    db: AsyncSession,
    client: WebDavClient,
    retention_count: int,
) -> int:
    """按保留数清理最旧的备份，且绝不删除仍被保留窗口内增量备份依赖的基线。"""
    stmt = (
        select(BackupRecord)
        .where(BackupRecord.status == "success")
        .order_by(BackupRecord.created_at.desc(), BackupRecord.id.desc())
    )
    rows = list((await db.execute(stmt)).scalars().all())
    if len(rows) <= retention_count:
        return 0

    by_id = {r.backup_id: r for r in rows}
    keep_ids: set[str] = set()
    # 先保护最近 retention_count 条记录及其全部祖先链
    for rec in rows[:retention_count]:
        cur: BackupRecord | None = rec
        visited: set[str] = set()
        while cur is not None and cur.backup_id not in visited:
            visited.add(cur.backup_id)
            keep_ids.add(cur.backup_id)
            cur = by_id.get(cur.parent_backup_id) if cur.parent_backup_id else None

    pruned = 0
    for rec in rows[retention_count:]:
        if rec.backup_id in keep_ids:
            continue
        await client.delete_file(rec.filename)
        await db.delete(rec)
        pruned += 1

    if pruned:
        await db.commit()
    return pruned


# ---------------- 从 WebDAV 同步远端列表（异机灾备） ----------------


def _read_manifest_from_archive(archive_path: Path) -> dict[str, Any]:
    with tarfile.open(archive_path, "r:gz") as tar:
        try:
            member = tar.getmember("manifest.json")
        except KeyError as exc:
            raise BizError(
                ErrorCode.PARAM_INVALID, "归档缺少 manifest.json，非有效清辞备份包"
            ) from exc
        fh = tar.extractfile(member)
        if fh is None:
            raise BizError(ErrorCode.PARAM_INVALID, "无法读取归档中的 manifest.json")
        data = json.loads(fh.read().decode("utf-8"))
        if not isinstance(data, dict) or "backup_id" not in data:
            raise BizError(ErrorCode.PARAM_INVALID, "manifest.json 格式无效")
        return data


async def sync_remote_backups(db: AsyncSession) -> dict[str, Any]:
    """扫描 WebDAV 远端目录，将尚未收录的备份清单同步到本地（支持异机灾备恢复）。"""
    cfg = await get_or_create_config(db)
    client = _build_client_from_config(cfg)
    remote_files = await client.list_files()

    existing_filenames = set((await db.execute(select(BackupRecord.filename))).scalars().all())
    existing_ids = set((await db.execute(select(BackupRecord.backup_id))).scalars().all())

    imported = 0
    skipped = 0
    errors: list[str] = []

    with tempfile.TemporaryDirectory(prefix="qingci_sync_") as tmp_dir:
        for rf in remote_files:
            if not _BACKUP_ARCHIVE_RE.match(rf.name):
                continue
            if rf.name in existing_filenames:
                skipped += 1
                continue
            local_path = Path(tmp_dir) / rf.name
            try:
                size = await client.download_file(rf.name, local_path)
                manifest = _read_manifest_from_archive(local_path)
                bid = str(manifest["backup_id"])
                if bid in existing_ids:
                    skipped += 1
                    continue

                created_raw = manifest.get("created_at")
                if isinstance(created_raw, str):
                    created_dt = datetime.fromisoformat(created_raw.replace("Z", "+00:00"))
                    created_naive = created_dt.replace(tzinfo=None)
                else:
                    created_naive = utc_now_naive()

                db_tables = manifest.get("db_tables") or {}
                changed_tables = sum(
                    1
                    for meta in db_tables.values()
                    if isinstance(meta, dict) and meta.get("changed")
                )
                files_map = manifest.get("files") or {}
                files_changed = manifest.get("files_changed") or []
                files_deleted = manifest.get("files_deleted") or []

                rec = BackupRecord(
                    backup_id=bid,
                    mode=str(manifest.get("mode", "full")),
                    trigger="synced",
                    status="success",
                    filename=rf.name,
                    base_backup_id=manifest.get("base_backup_id"),
                    parent_backup_id=manifest.get("parent_backup_id"),
                    size_bytes=size or rf.size,
                    db_tables_total=len(db_tables),
                    db_tables_changed=changed_tables,
                    files_total=len(files_map),
                    files_changed=len(files_changed),
                    files_deleted=len(files_deleted),
                    app_version=str(manifest.get("app_version", "")),
                    alembic_revision=str(manifest.get("alembic_revision", "")),
                    manifest_json=json.dumps(manifest, separators=(",", ":"), ensure_ascii=False),
                    error_message=None,
                    created_at=created_naive,
                )
                db.add(rec)
                existing_ids.add(bid)
                existing_filenames.add(rf.name)
                imported += 1
            except Exception as exc:
                errors.append(f"{rf.name}: {exc}")
            finally:
                local_path.unlink(missing_ok=True)

    if imported:
        await db.commit()

    return {
        "remote_total": len(remote_files),
        "imported": imported,
        "skipped": skipped,
        "errors": errors,
    }


# ---------------- 恢复备份（全量 + 链式增量） ----------------


async def _load_chain(db: AsyncSession, backup_id: str) -> list[BackupRecord]:
    stmt = select(BackupRecord).where(BackupRecord.status == "success")
    by_id = {r.backup_id: r for r in (await db.execute(stmt)).scalars()}
    target = by_id.get(backup_id)
    if target is None:
        raise BizError(ErrorCode.RESOURCE_NOT_FOUND, "备份不存在或未成功")
    return _resolve_chain(target, by_id)


def _upload_keys(manifest: dict[str, Any]) -> set[str]:
    files = manifest.get("files")
    if manifest.get("include_uploads") is not True or not isinstance(files, dict):
        raise BizError(ErrorCode.PARAM_INVALID, "此节点没有上传文件快照，请仅恢复数据库")
    if any(_safe_rel_path(key) != key for key in files):
        raise BizError(ErrorCode.PARAM_INVALID, "上传文件清单包含异常路径")
    return set(files)


def _current_upload_keys() -> set[str]:
    root = settings.upload_path
    return {
        path.relative_to(root).as_posix()
        for path in root.rglob("*")
        if not path.is_symlink() and path.is_file()
    }


async def preview_restore(db: AsyncSession, backup_id: str) -> dict[str, Any]:
    """只读取本地清单，不下载、不修改文件。实际恢复时再核验远端归档。"""
    chain = await _load_chain(db, backup_id)
    manifest = json.loads(chain[-1].manifest_json or "{}")
    if manifest.get("backup_id") != backup_id:
        raise BizError(ErrorCode.PARAM_INVALID, "本地备份清单不完整")
    tables = set(await _list_business_tables(db))
    snapshot = set(manifest.get("db_tables") or {})
    uploads = None
    if manifest.get("include_uploads") is True:
        needed = _upload_keys(manifest)
        current = await asyncio.to_thread(_current_upload_keys)
        uploads = {
            "add": len(needed - current),
            "replace": len(needed & current),
            "remove": len(current - needed),
        }
    return {
        "chain": [rec.backup_id for rec in chain],
        "tables": len(snapshot & tables),
        "skipped_tables": sorted(snapshot - tables),
        "preserved_tables": sorted(tables - snapshot),
        "uploads": uploads,
    }


async def restore_backup(
    backup_id: str,
    body: BackupRestoreRequest,
) -> dict[str, Any]:
    """将数据库和/或上传文件恢复到指定备份节点（自动回溯合并增量链）。"""
    if not body.restore_db and not body.restore_uploads:
        raise BizError(ErrorCode.PARAM_INVALID, "请至少勾选一项要恢复的内容（数据库或上传文件）")

    async with engine.connect() as lock_conn:
        got_lock = (
            await lock_conn.execute(
                text("SELECT GET_LOCK(:name, 0)"),
                {"name": BACKUP_LOCK_NAME},
            )
        ).scalar()
        if got_lock != 1:
            raise BizError(ErrorCode.RATE_LIMITED, "已有备份或恢复任务正在执行，请稍后再试")

        try:
            return await _restore_backup_locked(backup_id, body)
        finally:
            with contextlib.suppress(Exception):
                await lock_conn.execute(
                    text("SELECT RELEASE_LOCK(:name)"),
                    {"name": BACKUP_LOCK_NAME},
                )


async def _restore_backup_locked(
    backup_id: str,
    body: BackupRestoreRequest,
) -> dict[str, Any]:
    async with SessionLocal() as db:
        cfg = await get_or_create_config(db)
        client = _build_client_from_config(cfg)

        chain = await _load_chain(db, backup_id)

        with tempfile.TemporaryDirectory(prefix="qingci_restore_") as tmp_dir:
            tmp_root = Path(tmp_dir)
            archive_paths: list[tuple[BackupRecord, Path, dict[str, Any]]] = []

            for rec in chain:
                local_arc = tmp_root / f"{len(archive_paths)}.tar.gz"
                await client.download_file(rec.filename, local_arc)
                manifest = _read_manifest_from_archive(local_arc)
                if (
                    manifest != json.loads(rec.manifest_json or "{}")
                    or manifest.get("backup_id") != rec.backup_id
                ):
                    raise BizError(
                        ErrorCode.PARAM_INVALID, "远端归档与本地备份清单不一致，已停止恢复"
                    )
                archive_paths.append((rec, local_arc, manifest))

            target_manifest = archive_paths[-1][2]
            restored_tables = 0
            restored_rows = 0
            restored_files = 0
            removed_files = 0

            staged = None
            if body.restore_uploads:
                staged = await asyncio.to_thread(
                    _stage_uploads, archive_paths, target_manifest, tmp_root
                )

            # 1. 恢复数据库
            if body.restore_db:
                restored_tables, restored_rows = await _restore_database(
                    db, archive_paths, target_manifest
                )

            # 2. 恢复上传目录
            if staged is not None:
                restored_files, removed_files = _apply_uploads(*staged)

        logger.info(
            "WebDAV 恢复完成 | target={} 链长={} 恢复表={} 恢复行={} 恢复文件={} 清理多余文件={}",
            backup_id,
            len(chain),
            restored_tables,
            restored_rows,
            restored_files,
            removed_files,
        )
        return {
            "backup_id": backup_id,
            "chain_length": len(chain),
            "restored_db": body.restore_db,
            "restored_uploads": body.restore_uploads,
            "restored_tables": restored_tables,
            "restored_rows": restored_rows,
            "restored_files": restored_files,
            "removed_files": removed_files,
        }


def _stage_tables(
    archive_paths: list[tuple[BackupRecord, Path, dict[str, Any]]],
    metadata: dict[str, Any],
    existing: set[str],
) -> dict[str, Path]:
    """从新到旧顺序读取每个归档一次，所有表校验完毕后才允许开始写库。"""
    needed = existing.intersection(metadata)
    staged: dict[str, Path] = {}
    for _, arc_path, _ in reversed(archive_paths):
        if not needed:
            break
        with tarfile.open(arc_path, "r|gz") as tar:
            for member in tar:
                if not member.isfile() or not member.name.startswith("db/"):
                    continue
                table = member.name[3:].removesuffix(".jsonl.gz")
                if table not in needed or member.name != f"db/{table}.jsonl.gz":
                    continue
                fh = tar.extractfile(member)
                if fh is None:
                    raise BizError(ErrorCode.PARAM_INVALID, f"归档缺少表 {table}")
                meta = metadata[table]
                path = arc_path.parent / f"{table}.jsonl"
                digest = hashlib.sha256()
                rows = 0
                with gzip.GzipFile(fileobj=fh) as src, path.open("wb") as dest:
                    for line in src:
                        digest.update(line)
                        dest.write(line)
                        rows += 1
                if digest.hexdigest() != meta.get("sha256") or rows != meta.get("rows"):
                    raise BizError(ErrorCode.PARAM_INVALID, f"表 {table} 校验失败，已停止恢复")
                staged[table] = path
                needed.remove(table)
                if not needed:
                    break
    if needed or not staged:
        raise BizError(ErrorCode.PARAM_INVALID, "归档缺少业务表数据，已停止恢复")
    return staged


async def _restore_database(
    db: AsyncSession,
    archive_paths: list[tuple[BackupRecord, Path, dict[str, Any]]],
    target_manifest: dict[str, Any],
) -> tuple[int, int]:
    """在关闭外键检查的事务中按表恢复最新快照数据。"""
    existing_tables = set(await _list_business_tables(db))
    target_tables_meta: dict[str, Any] = target_manifest.get("db_tables") or {}

    staged_tables = await asyncio.to_thread(
        _stage_tables, archive_paths, target_tables_meta, existing_tables
    )
    restored_tables = 0
    restored_rows = 0

    await db.execute(text("SET FOREIGN_KEY_CHECKS = 0"))
    try:
        for tbl in staged_tables:
            await db.execute(text(f"DELETE FROM `{tbl}`"))

        for tbl, path in staged_tables.items():
            lines = path.read_bytes().splitlines()
            restored_tables += 1
            if not lines:
                continue

            # 查询当前表的真实列集合，忽略旧备份中可能已废弃的列
            col_rows = (
                await db.execute(
                    text("""
                        SELECT COLUMN_NAME
                        FROM information_schema.COLUMNS
                        WHERE TABLE_SCHEMA = DATABASE() AND TABLE_NAME = :tbl
                        """),
                    {"tbl": tbl},
                )
            ).all()
            valid_cols = {str(r[0]) for r in col_rows}

            first_obj = json.loads(lines[0])
            insert_cols = [c for c in first_obj if c in valid_cols and _SAFE_IDENT_RE.match(c)]
            if not insert_cols:
                raise BizError(ErrorCode.PARAM_INVALID, f"表 {tbl} 字段不兼容")

            cols_sql = ", ".join(f"`{c}`" for c in insert_cols)
            params_sql = ", ".join(f":p_{idx}" for idx in range(len(insert_cols)))
            insert_stmt = text(f"INSERT INTO `{tbl}` ({cols_sql}) VALUES ({params_sql})")

            batch: list[dict[str, Any]] = []
            for line in lines:
                obj = json.loads(line)
                row_params = {
                    f"p_{idx}": _decode_cell(obj.get(col)) for idx, col in enumerate(insert_cols)
                }
                batch.append(row_params)
                if len(batch) >= _BATCH_INSERT_SIZE:
                    await db.execute(insert_stmt, batch)
                    restored_rows += len(batch)
                    batch.clear()
            if batch:
                await db.execute(insert_stmt, batch)
                restored_rows += len(batch)

        await db.execute(text("SET FOREIGN_KEY_CHECKS = 1"))
        await db.commit()
    except BaseException:
        # 会话变量属于物理连接，事务回滚不会自动重置它。
        try:
            await db.execute(text("SET FOREIGN_KEY_CHECKS = 1"))
        except BaseException:
            await db.invalidate()
        await db.rollback()
        raise

    return restored_tables, restored_rows


def _stage_uploads(
    archive_paths: list[tuple[BackupRecord, Path, dict[str, Any]]],
    target_manifest: dict[str, Any],
    tmp_root: Path,
) -> tuple[Path, set[str]]:
    """先验证待恢复的完整文件快照，不修改线上文件。"""
    expected_files: dict[str, Any] = target_manifest.get("files") or {}
    staging = tmp_root / "uploads_staging"
    staging.mkdir(parents=True, exist_ok=True)

    # 预先按包顺序建立 files/{rel} 索引：靠后的包覆盖靠前的包
    needed = _upload_keys(target_manifest)
    extracted: set[str] = set()

    for _rec, arc_path, _arc_manifest in reversed(archive_paths):
        if len(extracted) >= len(needed):
            break
        with tarfile.open(arc_path, "r:gz") as tar:
            for member in tar.getmembers():
                if not member.isfile() or not member.name.startswith("files/"):
                    continue
                rel = _safe_rel_path(member.name[len("files/") :])
                if rel not in needed or rel in extracted:
                    continue
                fh = tar.extractfile(member)
                if fh is None:
                    continue
                dest = staging / rel
                dest.parent.mkdir(parents=True, exist_ok=True)
                with dest.open("wb") as out_fh:
                    shutil.copyfileobj(fh, out_fh)
                with dest.open("rb") as check:
                    digest = hashlib.file_digest(check, "sha256").hexdigest()
                if digest != expected_files[rel].get("sha256"):
                    raise BizError(ErrorCode.PARAM_INVALID, f"文件 {rel} 校验失败，已停止恢复")
                extracted.add(rel)
    if extracted != needed:
        raise BizError(ErrorCode.PARAM_INVALID, "备份链缺少上传文件，已停止恢复")
    for rel in needed:
        dest = settings.upload_path / rel
        if dest.resolve() != settings.upload_path.resolve() / rel or dest.is_symlink():
            raise BizError(ErrorCode.PARAM_INVALID, "恢复路径包含符号链接")
    return staging, needed


def _apply_uploads(staging: Path, needed: set[str]) -> tuple[int, int]:
    upload_root = settings.upload_path
    upload_root.mkdir(parents=True, exist_ok=True)

    # 1. 写入还原出的文件
    restored_files = 0
    for rel in sorted(needed):
        src = staging / rel
        dst = upload_root / rel
        dst.parent.mkdir(parents=True, exist_ok=True)
        shutil.copy2(src, dst)
        restored_files += 1

    # 2. 清理目标快照中不存在的多余文件
    removed_files = 0
    for root_str, _dirnames, filenames in os.walk(upload_root, topdown=False):
        root_path = Path(root_str)
        for fname in filenames:
            full_path = root_path / fname
            if full_path.is_symlink() or not full_path.is_file():
                continue
            rel = full_path.relative_to(upload_root).as_posix()
            if rel not in needed:
                full_path.unlink(missing_ok=True)
                removed_files += 1
        # 清理空子目录
        if root_path != upload_root:
            with contextlib.suppress(OSError):
                root_path.rmdir()

    return restored_files, removed_files


# ---------------- 删除备份 ----------------


async def delete_backup(
    db: AsyncSession,
    backup_id: str,
    *,
    cascade: bool = False,
    delete_remote: bool = True,
) -> dict[str, Any]:
    """删除备份记录及（可选）远端文件。若被其他增量依赖，需显式传 ``cascade=True``。"""
    stmt = select(BackupRecord)
    all_rows = list((await db.execute(stmt)).scalars().all())
    by_id = {r.backup_id: r for r in all_rows}
    target = by_id.get(backup_id)
    if target is None:
        raise BizError(ErrorCode.RESOURCE_NOT_FOUND, f"备份记录 {backup_id} 不存在")

    # 找出所有直接或间接依赖 target 的后代增量记录
    dependents: list[BackupRecord] = []
    queue = [backup_id]
    seen = {backup_id}
    while queue:
        cur_id = queue.pop(0)
        for row in all_rows:
            if row.parent_backup_id == cur_id and row.backup_id not in seen:
                seen.add(row.backup_id)
                dependents.append(row)
                queue.append(row.backup_id)

    if dependents and not cascade:
        raise BizError(
            ErrorCode.PARAM_INVALID,
            f"有 {len(dependents)} 条增量备份依赖此记录，请勾选级联删除后再试",
            http_status=409,
        )

    to_delete = [target, *dependents]
    if delete_remote:
        cfg = await get_or_create_config(db)
        if cfg.url:
            client = _build_client_from_config(cfg)
            for rec in to_delete:
                if rec.status == "success" and rec.filename:
                    with contextlib.suppress(BizError):
                        await client.delete_file(rec.filename)

    for rec in to_delete:
        await db.delete(rec)
    await db.commit()

    return {
        "deleted_ids": [r.backup_id for r in to_delete],
        "deleted_count": len(to_delete),
    }
