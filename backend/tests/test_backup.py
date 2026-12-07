"""WebDAV 全量/增量备份与恢复单元测试。"""

from __future__ import annotations

import json
import tarfile
from datetime import date, datetime, time
from decimal import Decimal
from pathlib import Path

import pytest

from app.core.errors import BizError
from app.modules.backup.models import BackupRecord
from app.modules.backup.schemas import WebDavConfigUpdate
from app.modules.backup.service import (
    _decode_cell,
    _encode_cell,
    _resolve_chain,
    _restore_uploads,
    _safe_rel_path,
    _scan_uploads_dir,
    decrypt_password,
    encrypt_password,
)
from app.modules.backup.webdav import WebDavClient


def test_password_encrypt_roundtrip() -> None:
    cipher = encrypt_password("s3cret-dav-pass!")
    assert cipher is not None
    assert cipher != "s3cret-dav-pass!"
    assert decrypt_password(cipher) == "s3cret-dav-pass!"
    assert encrypt_password("") is None
    assert decrypt_password(None) == ""


def test_cell_codec_preserves_types() -> None:
    dt = datetime(2026, 12, 7, 17, 30, 45)
    d = date(2026, 12, 7)
    t = time(17, 30, 45)
    dec = Decimal("12345.6789")
    raw = b"\x00\x01\xffhello"

    assert _decode_cell(_encode_cell(dt)) == dt
    assert _decode_cell(_encode_cell(d)) == d
    assert _decode_cell(_encode_cell(t)) == t
    assert _decode_cell(_encode_cell(dec)) == dec
    assert _decode_cell(_encode_cell(raw)) == raw
    assert _decode_cell(_encode_cell({"a": 1})) == '{"a": 1}'
    assert _decode_cell(_encode_cell([1, 2])) == "[1, 2]"
    assert _decode_cell(_encode_cell(None)) is None


def test_safe_rel_path_rejects_traversal() -> None:
    assert _safe_rel_path("blog/2026/a.webp") == "blog/2026/a.webp"
    assert _safe_rel_path("/blog//a.webp/") == "blog/a.webp"
    with pytest.raises(BizError):
        _safe_rel_path("../etc/passwd")
    with pytest.raises(BizError):
        _safe_rel_path("blog/../../secret")


def test_propfind_xml_parsing() -> None:
    xml_body = b"""<?xml version="1.0" encoding="utf-8"?>
    <D:multistatus xmlns:D="DAV:">
      <D:response>
        <D:href>/dav/qingci-backup/</D:href>
        <D:propstat>
          <D:prop>
            <D:resourcetype><D:collection/></D:resourcetype>
          </D:prop>
        </D:propstat>
      </D:response>
      <D:response>
        <D:href>/dav/qingci-backup/qingci_20261207_100000_full.tar.gz</D:href>
        <D:propstat>
          <D:prop>
            <D:getcontentlength>4096</D:getcontentlength>
            <D:getlastmodified>Mon, 07 Dec 2026 10:00:00 GMT</D:getlastmodified>
            <D:resourcetype/>
          </D:prop>
        </D:propstat>
      </D:response>
      <D:response>
        <D:href>/dav/qingci-backup/qingci_20261207_120000_inc.tar.gz</D:href>
        <D:propstat>
          <D:prop>
            <D:getcontentlength>512</D:getcontentlength>
            <D:resourcetype/>
          </D:prop>
        </D:propstat>
      </D:response>
    </D:multistatus>
    """
    client = WebDavClient(base_url="https://dav.example.com/dav", remote_dir="/qingci-backup")
    files = client._parse_propfind(xml_body, "https://dav.example.com/dav/qingci-backup/")
    assert [f.name for f in files] == [
        "qingci_20261207_120000_inc.tar.gz",
        "qingci_20261207_100000_full.tar.gz",
    ]
    assert files[0].size == 512
    assert files[1].size == 4096


def test_resolve_chain_orders_full_to_target() -> None:
    now = datetime(2026, 12, 7, 12, 0, 0)
    r_full = BackupRecord(
        backup_id="20261207_100000_full",
        mode="full",
        filename="qingci_20261207_100000_full.tar.gz",
        created_at=now,
    )
    r_inc1 = BackupRecord(
        backup_id="20261207_110000_inc",
        mode="incremental",
        filename="qingci_20261207_110000_inc.tar.gz",
        base_backup_id=r_full.backup_id,
        parent_backup_id=r_full.backup_id,
        created_at=now,
    )
    r_inc2 = BackupRecord(
        backup_id="20261207_120000_inc",
        mode="incremental",
        filename="qingci_20261207_120000_inc.tar.gz",
        base_backup_id=r_full.backup_id,
        parent_backup_id=r_inc1.backup_id,
        created_at=now,
    )
    by_id = {r.backup_id: r for r in (r_full, r_inc1, r_inc2)}
    chain = _resolve_chain(r_inc2, by_id)
    assert [r.backup_id for r in chain] == [
        "20261207_100000_full",
        "20261207_110000_inc",
        "20261207_120000_inc",
    ]


def test_incremental_upload_scan_and_restore(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    uploads = tmp_path / "uploads"
    uploads.mkdir()
    (uploads / "a.txt").write_text("v1", encoding="utf-8")
    (uploads / "sub").mkdir()
    (uploads / "sub" / "b.txt").write_text("keep", encoding="utf-8")

    # 1. 全量扫描并打包
    snap1 = _scan_uploads_dir(uploads, {})
    assert set(snap1.keys()) == {"a.txt", "sub/b.txt"}

    arc1 = tmp_path / "full.tar.gz"
    manifest1 = {"backup_id": "b1", "mode": "full", "files": snap1}
    with tarfile.open(arc1, "w:gz") as tar:
        for rel in snap1:
            tar.add(uploads / rel, arcname=f"files/{rel}")

    # 2. 修改 a.txt、新增 c.txt、删除 sub/b.txt → 增量扫描并打包
    (uploads / "a.txt").write_text("v2-updated", encoding="utf-8")
    (uploads / "c.txt").write_text("new-file", encoding="utf-8")
    (uploads / "sub" / "b.txt").unlink()

    snap2 = _scan_uploads_dir(uploads, snap1)
    assert set(snap2.keys()) == {"a.txt", "c.txt"}
    changed = [
        rel for rel, m in snap2.items() if rel not in snap1 or snap1[rel]["sha256"] != m["sha256"]
    ]
    assert set(changed) == {"a.txt", "c.txt"}

    arc2 = tmp_path / "inc.tar.gz"
    manifest2 = {"backup_id": "b2", "mode": "incremental", "files": snap2}
    with tarfile.open(arc2, "w:gz") as tar:
        for rel in changed:
            tar.add(uploads / rel, arcname=f"files/{rel}")

    # 3. 模拟目录被破坏（写入脏文件、清空旧文件），再从 [full, inc] 恢复到 snap2
    (uploads / "a.txt").write_text("corrupted", encoding="utf-8")
    (uploads / "c.txt").unlink()
    (uploads / "extra_dirty.txt").write_text("should-be-removed", encoding="utf-8")

    from app.core.config import settings

    monkeypatch.setattr(settings, "UPLOAD_DIR", str(uploads))
    now = datetime(2026, 12, 7, 12, 0, 0)
    r1 = BackupRecord(backup_id="b1", mode="full", filename="full.tar.gz", created_at=now)
    r2 = BackupRecord(backup_id="b2", mode="incremental", filename="inc.tar.gz", created_at=now)

    restored, removed = _restore_uploads(
        [(r1, arc1, manifest1), (r2, arc2, manifest2)],
        manifest2,
        tmp_path / "restore_work",
    )
    assert restored == 2
    assert removed == 1
    assert (uploads / "a.txt").read_text(encoding="utf-8") == "v2-updated"
    assert (uploads / "c.txt").read_text(encoding="utf-8") == "new-file"
    assert not (uploads / "extra_dirty.txt").exists()
    assert not (uploads / "sub" / "b.txt").exists()


def test_config_update_schema_validation() -> None:
    cfg = WebDavConfigUpdate(
        enabled=True,
        url="https://dav.jianguoyun.com/dav/",
        username="user@example.com",
        remote_dir="qingci-backup/",
    )
    assert cfg.url == "https://dav.jianguoyun.com/dav"
    assert cfg.remote_dir == "/qingci-backup"

    with pytest.raises(ValueError):
        WebDavConfigUpdate(url="ftp://invalid.example.com")

    with pytest.raises(ValueError):
        WebDavConfigUpdate(url="https://dav.example.com", remote_dir="/a/../b")

    # JSON 序列化兼容性检查
    assert json.loads(cfg.model_dump_json())["remote_dir"] == "/qingci-backup"
