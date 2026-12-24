"""WebDAV 全量/增量备份与恢复单元测试。"""

from __future__ import annotations

import asyncio
import gzip
import hashlib
import json
import tarfile
from datetime import date, datetime, time
from decimal import Decimal
from pathlib import Path

import pytest
from sqlalchemy import text

from app.core.errors import BizError
from app.modules.backup.models import BackupRecord
from app.modules.backup.schemas import WebDavConfigUpdate
from app.modules.backup.service import (
    _apply_uploads,
    _decode_cell,
    _dump_table_jsonl,
    _encode_cell,
    _resolve_chain,
    _safe_rel_path,
    _scan_uploads_dir,
    _stage_uploads,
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
    manifest2 = {"include_uploads": True, "backup_id": "b2", "mode": "incremental", "files": snap2}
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

    for manifest in [
        {"include_uploads": False, "files": {}},
        {"include_uploads": True, "files": {"missing.txt": {}}},
        {"include_uploads": True, "files": {"a.txt": {"sha256": "broken"}}},
    ]:
        with pytest.raises(BizError):
            _stage_uploads([(r2, arc2, manifest2)], manifest, tmp_path / "check")
        assert (uploads / "extra_dirty.txt").exists()
        assert (uploads / "a.txt").read_text() == "corrupted"

    staged = _stage_uploads(
        [(r1, arc1, manifest1), (r2, arc2, manifest2)],
        manifest2,
        tmp_path / "restore_work",
    )
    restored, removed = _apply_uploads(*staged)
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


def test_restore_preview_and_roundtrip(
    client, tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """真实测试库 + 临时文件存储。只替换 WebDAV 的传输层。"""
    from cryptography.fernet import Fernet

    from app.core.config import settings
    from tests.auth_helpers import bind_totp, setup_account

    setup_account(client)
    bind_totp(client)
    uploads = tmp_path / "site"
    uploads.mkdir()
    monkeypatch.setattr(settings, "UPLOAD_DIR", str(uploads))

    async def put(_self, filename: str, path: Path) -> None:
        await asyncio.to_thread(
            (tmp_path / filename).write_bytes, await asyncio.to_thread(path.read_bytes)
        )

    async def get(_self, filename: str, path: Path) -> int:
        return await asyncio.to_thread(
            path.write_bytes, await asyncio.to_thread((tmp_path / filename).read_bytes)
        )

    monkeypatch.setattr(WebDavClient, "upload_file", put)
    monkeypatch.setattr(WebDavClient, "download_file", get)
    prefix = "/api/backup"
    assert (
        client.put(prefix + "/config", json={"url": "https://dav.example.org"}).json()["code"] == 0
    )

    def run(mode: str, uploads: bool = True) -> str:
        response = client.post(
            prefix + "/run", json={"mode": mode, "include_uploads": uploads}
        ).json()
        assert response["code"] == 0, response["message"]
        return response["data"]["record"]["backup_id"]

    def preview(node: str) -> dict:
        return client.get(f"{prefix}/records/{node}/preview").json()["data"]

    assert client.post("/api/ws/todos", json={"title": "保留"}).status_code == 201
    (uploads / "old").write_text("baseline")
    base = run("full")
    (uploads / "new").write_text("delta")
    inc = run("incremental")
    db_only = run("incremental", False)
    assert preview(db_only)["uploads"] is None
    assert client.post("/api/ws/todos", json={"title": "稍后新增"}).status_code == 201
    (uploads / "other").write_text("only local")
    (uploads / "old").unlink()
    (uploads / "new").write_text("changed")
    info = preview(inc)
    assert info["chain"] == [base, inc]
    assert {"users", "totp_secrets", "ssh_hosts", "ssl_certificates"} <= set(
        info["security_tables"]
    )
    assert info["uploads"] == {"add": 1, "replace": 1, "remove": 1}
    records = client.get(prefix + "/status").json()["data"]["records"]
    assert next(r for r in records if r["backup_id"] == base)["dependents_count"] == 2
    blocked = client.post(f"{prefix}/records/{db_only}/restore", json={}).json()
    assert blocked["code"] != 0
    assert (uploads / "other").exists()
    assert client.get("/api/ws/todos").json()["data"]["total"] == 2

    # 增量包未修改 TOTP，必须检查全量基线里的密文，并在覆盖前拒绝错误密钥。
    with monkeypatch.context() as other_site:
        other_site.setattr(settings, "FERNET_KEY", Fernet.generate_key().decode())
        refused = client.post(f"{prefix}/records/{inc}/restore", json={}).json()
        assert refused["code"] != 0 and "FERNET_KEY" in refused["message"]
        assert (uploads / "other").read_text() == "only local"
        assert (uploads / "new").read_text() == "changed"
        assert client.get("/api/ws/todos").json()["data"]["total"] == 2

        from tests.auth_helpers import TEST_PASSWORD

        assert (
            client.post("/api/auth/totp/disable", json={"password": TEST_PASSWORD}).json()["code"]
            == 0
        )
        kept = client.post(
            f"{prefix}/records/{inc}/restore",
            json={"preserve_security": True, "restore_uploads": False},
        ).json()
        assert kept["code"] == 0, kept["message"]
        assert kept["data"]["restored_tables"] == info["tables"] - len(info["security_tables"])
        assert client.get("/api/auth/me").json()["data"]["totp_enabled"] is False
        assert client.get("/api/ws/todos").json()["data"]["total"] == 1
        assert (uploads / "other").exists()

    result = client.post(f"{prefix}/records/{inc}/restore", json={}).json()
    assert result["code"] == 0, result["message"]
    assert (uploads / "old").read_text() == "baseline"
    assert (uploads / "new").read_text() == "delta"
    assert not (uploads / "other").exists()
    assert client.get("/api/ws/todos").json()["data"]["total"] == 1


@pytest.mark.asyncio
async def test_streamed_table_matches_legacy_jsonl(db, tmp_path: Path) -> None:
    """跨越游标批次和压缩分块后，旧版的表摘要仍可用于增量备份。"""
    await db.execute(text("CREATE TEMPORARY TABLE sample (id INT PRIMARY KEY, body TEXT)"))
    path = tmp_path / "sample.jsonl.gz"
    assert await _dump_table_jsonl(db, "sample", path) == (0, hashlib.sha256(b"").hexdigest())
    assert gzip.decompress(path.read_bytes()) == b""

    rows = [{"id": i, "body": "中文\n" * 100} for i in range(600)]
    await db.execute(text("INSERT INTO sample (id, body) VALUES (:id, :body)"), rows)
    count, digest = await _dump_table_jsonl(db, "sample", path)
    expected = b"".join(
        json.dumps(row, separators=(",", ":"), ensure_ascii=False, sort_keys=True).encode() + b"\n"
        for row in rows
    )
    assert count == len(rows)
    assert digest == hashlib.sha256(expected).hexdigest()
    assert gzip.decompress(path.read_bytes()) == expected
    assert (await db.execute(text("SELECT 1"))).scalar_one() == 1
