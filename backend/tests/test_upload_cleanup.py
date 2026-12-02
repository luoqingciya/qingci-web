"""上传文件的清理（规划书 196 行）。

两条要求：「内容删除时清理关联图片」与「每周巡检清理孤儿文件」。
这里同时守住一个反面：**被别处引用的图片不能误删**。
"""

from __future__ import annotations

import os
import time

from fastapi.testclient import TestClient
from sqlalchemy.ext.asyncio import AsyncSession

from app.core.config import settings
from app.modules.upload import cleanup
from tests.auth_helpers import setup_account
from tests.test_upload import _disk_path, _image_bytes, _upload

POSTS = "/api/blog/admin/posts"
SHARES = "/api/share/admin/shares"


def _age_file(url: str, *, hours: int = 48) -> None:
    """把文件 mtime 往前拨，绕开「新文件 24 小时宽限期」。

    宽限期是给「刚上传还没保存进正文」的图片用的，不拨时间的话
    刚上传的文件永远不会被判成孤儿。
    """
    path = _disk_path(url)
    stamp = time.time() - hours * 3600
    os.utime(path, (stamp, stamp))


def _upload_image(client: TestClient, name: str, scene: str = "blog_cover") -> str:
    """上传一张图并返回 URL。`blog_cover` 与 `share_image` 都会额外生成缩略图。"""
    response = _upload(
        client, scene=scene, filename=name, data=_image_bytes(), content_type="image/jpeg"
    )
    assert response.status_code == 200, response.text
    return response.json()["data"]["url"]


def _thumb_of(url: str) -> str:
    return url.replace(".webp", "_thumb.webp")


def _create_post(client: TestClient, **overrides: object) -> dict:
    payload: dict[str, object] = {"title": "文章", "content": "正文"}
    payload.update(overrides)
    response = client.post(POSTS, json=payload)
    assert response.status_code == 201, response.text
    return response.json()["data"]


# ---------------- 纯函数 ----------------


def test_url_to_relative_only_accepts_internal_paths() -> None:
    assert cleanup.url_to_relative("/uploads/blog/2026/10/a.webp") == "blog/2026/10/a.webp"
    # 外链没有对应的磁盘文件，不参与判定
    assert cleanup.url_to_relative("https://cdn.example.com/a.webp") is None
    assert cleanup.url_to_relative(None) is None


def test_collect_urls_from_handles_markdown_and_lists() -> None:
    urls = cleanup.collect_urls_from(
        "/uploads/a.webp",
        "正文 ![图](/uploads/b.webp) 与裸链接 /uploads/c.webp",
        ["/uploads/d.webp", "https://外链/x.webp"],
    )

    assert urls == {
        "/uploads/a.webp",
        "/uploads/b.webp",
        "/uploads/c.webp",
        "/uploads/d.webp",
    }


def test_thumb_is_protected_when_main_image_is_referenced() -> None:
    """主图还在，它的缩略图就不该被判成孤儿。"""
    protected = cleanup.expand_with_thumbs({"blog/2026/10/a.webp"})

    assert "blog/2026/10/a.webp" in protected
    assert "blog/2026/10/a_thumb.webp" in protected


# ---------------- 删除内容时清理关联图片 ----------------


def test_deleting_post_removes_its_own_cover(client: TestClient) -> None:
    setup_account(client)
    cover = _upload_image(client, "own-cover.jpg")
    post = _create_post(client, title="独占封面", cover=cover)
    assert _disk_path(cover).is_file()

    assert client.delete(f"{POSTS}/{post['id']}").json()["code"] == 0

    assert not _disk_path(cover).exists()
    # 缩略图是主图的派生物，跟着一起删
    assert not _disk_path(_thumb_of(cover)).exists()


def test_deleting_post_removes_inline_images(client: TestClient) -> None:
    """正文 Markdown 里的图片也算它用到的。"""
    setup_account(client)
    inline = _upload_image(client, "inline.jpg")
    post = _create_post(client, title="带图正文", content=f"看图\n\n![]({inline})\n")

    client.delete(f"{POSTS}/{post['id']}")

    assert not _disk_path(inline).exists()


def test_shared_image_survives_when_one_referrer_is_deleted(client: TestClient) -> None:
    """同一张图被两处引用时，删掉其中一处**不能**删文件。"""
    setup_account(client)
    cover = _upload_image(client, "shared.jpg")
    first = _create_post(client, title="先写的", cover=cover)
    _create_post(client, title="后写的", cover=cover)

    client.delete(f"{POSTS}/{first['id']}")

    assert _disk_path(cover).is_file()
    assert _disk_path(_thumb_of(cover)).is_file()


def test_image_used_by_site_config_survives(client: TestClient) -> None:
    """站点配置引用的图（首屏图）不该被文章删除连带清掉。"""
    setup_account(client)
    hero = _upload_image(client, "hero.jpg")
    assert client.put("/api/home/config", json={"hero_images": [hero]}).status_code == 200
    post = _create_post(client, title="也用了这张", cover=hero)

    client.delete(f"{POSTS}/{post['id']}")

    assert _disk_path(hero).is_file()


def test_deleting_share_removes_its_images(client: TestClient) -> None:
    setup_account(client)
    image = _upload_image(client, "share-pic.jpg", scene="share_image")
    created = client.post(SHARES, json={"content": "带图", "images": [image]}).json()["data"]
    assert _disk_path(image).is_file()

    assert client.delete(f"{SHARES}/{created['id']}").json()["code"] == 0

    assert not _disk_path(image).exists()


# ---------------- 巡检孤儿文件 ----------------


async def test_purge_orphans_finds_unreferenced(client: TestClient, db: AsyncSession) -> None:
    setup_account(client)
    used = _upload_image(client, "used.jpg")
    _create_post(client, title="用了图", cover=used)
    orphan = _upload_image(client, "orphan.jpg")  # 上传了却没用在任何地方
    _age_file(orphan)  # 越过 24 小时宽限期，才参与孤儿判定

    # 跨会话：先结束本会话事务，否则读不到 HTTP 侧刚提交的数据
    await db.rollback()
    result = await cleanup.purge_orphans(db, dry_run=True)

    assert orphan.removeprefix("/uploads/") in result["files"]
    assert used.removeprefix("/uploads/") not in result["files"]
    # dry_run 只报告不删
    assert _disk_path(orphan).is_file()


async def test_purge_orphans_force_deletes(client: TestClient, db: AsyncSession) -> None:
    setup_account(client)
    orphan = _upload_image(client, "to-delete.jpg")
    _age_file(orphan)

    await db.rollback()
    result = await cleanup.purge_orphans(db, dry_run=False)

    assert result["removed"] >= 1
    assert not _disk_path(orphan).exists()


async def test_purge_orphans_never_touches_proctor(client: TestClient, db: AsyncSession) -> None:
    """考试抓拍有独立的 30 天策略，巡检**不能**碰它——否则两套策略会打架。"""
    setup_account(client)
    snapshot = settings.upload_path / "proctor" / "1" / "2" / "snap.webp"
    snapshot.parent.mkdir(parents=True, exist_ok=True)
    snapshot.write_bytes(b"fake-snapshot")

    await db.rollback()
    result = await cleanup.purge_orphans(db, dry_run=False)

    assert snapshot.is_file()
    assert "proctor/1/2/snap.webp" not in result["files"]


# ---------------- 站点外观资源的引用判定 ----------------


def _upload_svg(client: TestClient, scene: str, name: str) -> str:
    response = _upload(
        client,
        scene=scene,
        filename=name,
        data=b'<svg xmlns="http://www.w3.org/2000/svg"><rect width="8" height="8"/></svg>',
        content_type="image/svg+xml",
    )
    assert response.status_code == 200, response.text
    return response.json()["data"]["url"]


async def test_purge_orphans_never_touches_site_appearance_files(
    client: TestClient, db: AsyncSession
) -> None:
    """背景图 / 站点图标 / 备案图标被站点配置引用，巡检**不能**删。

    背景图藏在 ``theme`` JSON 里——此前扫描漏了它，每周 ``purge-orphans --force``
    会把背景图当孤儿删掉：平时浏览器缓存撑着看不出来，Ctrl+强刷一绕过缓存
    就是 404，表现为「背景/图标丢失」。
    """
    setup_account(client)
    background = _upload_image(client, "bg.jpg", scene="site_background")
    favicon = _upload_svg(client, "site_icon", "favicon.svg")
    police_icon = _upload_svg(client, "beian_icon", "police.svg")

    response = client.put(
        "/api/home/config",
        json={
            "theme": {"background_image": background},
            "favicon": favicon,
            "police_icon": police_icon,
        },
    )
    assert response.status_code == 200, response.text
    assert _disk_path(background).is_file()

    # 跨会话：先结束本会话事务，否则读不到 HTTP 侧刚提交的数据
    await db.rollback()
    result = await cleanup.purge_orphans(db, dry_run=False)

    assert _disk_path(background).is_file()
    assert _disk_path(favicon).is_file()
    assert _disk_path(police_icon).is_file()
    for url in (background, favicon, police_icon):
        assert url.removeprefix("/uploads/") not in result["files"]


def test_double_slash_proctor_static_is_blocked(client: TestClient) -> None:
    """`/uploads//proctor/...` 双斜杠不得绕过拦截路由落入 StaticFiles。"""
    snapshot = settings.upload_path / "proctor" / "1" / "2" / "secret.webp"
    snapshot.parent.mkdir(parents=True, exist_ok=True)
    snapshot.write_bytes(b"secret-webp")

    resp = client.get("/uploads//proctor/1/2/secret.webp")
    assert resp.status_code == 404


async def test_remove_unreferenced_ignores_traversal_and_proctor(
    client: TestClient, db: AsyncSession
) -> None:
    """remove_unreferenced 绝不允许删除 proctor 目录或路径穿越目标。"""
    setup_account(client)
    snapshot = settings.upload_path / "proctor" / "1" / "2" / "keep.webp"
    snapshot.parent.mkdir(parents=True, exist_ok=True)
    snapshot.write_bytes(b"keep-snapshot")
    outside = settings.upload_path.parent / ".pytest_outside_keep.txt"
    outside.write_text("keep", encoding="utf-8")

    try:
        removed = await cleanup.remove_unreferenced(
            db,
            [
                "/uploads/proctor/1/2/keep.webp",
                f"/uploads/../{outside.name}",
            ],
        )
        assert removed == []
        assert snapshot.is_file()
        assert outside.is_file()
    finally:
        outside.unlink(missing_ok=True)
