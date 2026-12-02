"""统一上传（规划书 3.4）。

测试写入 ``backend/.pytest_uploads``（conftest 已把 ``UPLOAD_DIR`` 指向该目录），
不会污染真实上传目录。
"""

from __future__ import annotations

import io
import os
import re
from pathlib import Path

from fastapi.testclient import TestClient
from PIL import Image

from app.core.config import settings
from tests.auth_helpers import setup_account


def _image_bytes(
    fmt: str = "JPEG",
    size: tuple[int, int] = (2400, 1200),
    *,
    mode: str = "RGB",
    noise: bool = False,
) -> bytes:
    buffer = io.BytesIO()
    if noise:
        # 随机噪点几乎不可压缩，用于构造大文件
        image = Image.frombytes("RGB", size, os.urandom(size[0] * size[1] * 3))
    elif mode == "RGBA":
        image = Image.new("RGBA", size, (120, 160, 220, 128))
    else:
        image = Image.new("RGB", size, (120, 160, 220))
    image.save(buffer, format=fmt)
    return buffer.getvalue()


def _upload(
    client: TestClient,
    *,
    scene: str,
    filename: str,
    data: bytes,
    content_type: str = "application/octet-stream",
):
    return client.post(
        "/api/upload",
        data={"scene": scene},
        files={"file": (filename, data, content_type)},
    )


def _disk_path(url: str) -> Path:
    return settings.upload_path / url.removeprefix("/uploads/")


def test_upload_requires_authentication(client: TestClient) -> None:
    response = _upload(client, scene="blog_cover", filename="a.jpg", data=_image_bytes())

    assert response.status_code == 401
    assert response.json()["code"] == 20000


def test_unknown_scene_is_rejected(client: TestClient) -> None:
    setup_account(client)

    response = _upload(client, scene="nope", filename="a.jpg", data=_image_bytes())

    assert response.status_code == 400
    assert response.json()["code"] == 10001


def test_disallowed_extension_is_rejected(client: TestClient) -> None:
    setup_account(client)

    # blog_cover 不允许 gif
    response = _upload(client, scene="blog_cover", filename="a.gif", data=_image_bytes("GIF"))

    assert response.status_code == 400
    assert "只允许" in response.json()["message"]


def test_non_image_content_is_rejected(client: TestClient) -> None:
    setup_account(client)

    response = _upload(
        client, scene="blog_cover", filename="fake.jpg", data=b"this is not an image"
    )

    assert response.status_code == 400
    assert "不是有效的图片" in response.json()["message"]


def test_blog_cover_is_converted_to_webp_with_thumbnail(client: TestClient) -> None:
    setup_account(client)

    body = _upload(
        client,
        scene="blog_cover",
        filename="cover.jpg",
        data=_image_bytes("JPEG", (2400, 1200)),
    ).json()

    assert body["code"] == 0
    data = body["data"]
    assert data["url"].startswith("/uploads/blog/")
    assert data["url"].endswith(".webp")
    assert data["thumb_url"].endswith("_thumb.webp")
    assert data["mime"] == "image/webp"
    assert data["size"] > 0

    # 落盘校验：主图按长边 1920 缩放，缩略图按 400
    with Image.open(_disk_path(data["url"])) as main:
        assert main.format == "WEBP"
        assert max(main.size) == settings.IMAGE_MAX_EDGE
        assert main.size == (1920, 960)

    with Image.open(_disk_path(data["thumb_url"])) as thumb:
        assert thumb.format == "WEBP"
        assert max(thumb.size) == 400
        assert thumb.size == (400, 200)


def test_small_image_is_not_upscaled(client: TestClient) -> None:
    setup_account(client)

    body = _upload(
        client, scene="blog_cover", filename="small.png", data=_image_bytes("PNG", (300, 200))
    ).json()

    with Image.open(_disk_path(body["data"]["url"])) as image:
        assert image.size == (300, 200)


def test_rgba_png_keeps_alpha(client: TestClient) -> None:
    setup_account(client)

    body = _upload(
        client,
        scene="blog_image",
        filename="alpha.png",
        data=_image_bytes("PNG", (400, 400), mode="RGBA"),
    ).json()

    assert body["code"] == 0
    with Image.open(_disk_path(body["data"]["url"])) as image:
        assert image.mode == "RGBA"


def test_animated_gif_becomes_webp(client: TestClient) -> None:
    setup_account(client)
    frames = [Image.new("RGB", (80, 60), color) for color in ("red", "blue", "green")]
    buffer = io.BytesIO()
    frames[0].save(
        buffer,
        format="GIF",
        save_all=True,
        append_images=frames[1:],
        duration=100,
        loop=0,
    )

    body = _upload(client, scene="blog_image", filename="anim.gif", data=buffer.getvalue()).json()

    assert body["code"] == 0
    with Image.open(_disk_path(body["data"]["url"])) as image:
        assert image.format == "WEBP"
        # 动图应保留多帧
        assert getattr(image, "n_frames", 1) >= 2


def test_scene_size_limit_is_enforced(client: TestClient) -> None:
    setup_account(client)

    # blog_cover 上限 5MB，用不可压缩噪点图构造超限文件
    response = _upload(
        client,
        scene="blog_cover",
        filename="huge.png",
        data=_image_bytes("PNG", (2400, 2400), noise=True),
    )

    assert response.status_code == 400
    assert "超过" in response.json()["message"]


def test_beian_icon_keeps_original_format(client: TestClient) -> None:
    setup_account(client)

    body = _upload(
        client,
        scene="beian_icon",
        filename="police.png",
        data=_image_bytes("PNG", (60, 60)),
    ).json()

    assert body["code"] == 0
    data = body["data"]
    # 备案图标不转 WebP、不生成缩略图
    assert data["url"].startswith("/uploads/beian/")
    assert data["url"].endswith(".png")
    assert data["thumb_url"] is None
    assert data["mime"] == "image/png"


def test_beian_icon_accepts_svg(client: TestClient) -> None:
    setup_account(client)
    svg = b'<?xml version="1.0"?><svg xmlns="http://www.w3.org/2000/svg"></svg>'

    body = _upload(client, scene="beian_icon", filename="icon.svg", data=svg).json()

    assert body["code"] == 0
    assert body["data"]["url"].endswith(".svg")
    assert body["data"]["mime"] == "image/svg+xml"


def test_beian_icon_rejects_svg_extension_with_non_svg_content(
    client: TestClient,
) -> None:
    setup_account(client)

    response = _upload(
        client,
        scene="beian_icon",
        filename="fake.svg",
        data=b"<html>not an svg</html>",
    )

    assert response.status_code == 400
    assert "内容与" in response.json()["message"]


def test_beian_icon_200kb_limit(client: TestClient) -> None:
    setup_account(client)

    response = _upload(
        client,
        scene="beian_icon",
        filename="big.png",
        data=_image_bytes("PNG", (800, 800), noise=True),
    )

    assert response.status_code == 400
    assert "200KB" in response.json()["message"]


def test_uploaded_file_is_served_statically(client: TestClient) -> None:
    setup_account(client)
    url = _upload(client, scene="blog_cover", filename="c.jpg", data=_image_bytes()).json()["data"][
        "url"
    ]

    response = client.get(url)

    assert response.status_code == 200
    assert response.headers["content-type"].startswith("image/webp")


def test_filename_is_randomised(client: TestClient) -> None:
    setup_account(client)
    payload = _image_bytes()

    first = _upload(client, scene="blog_cover", filename="same.jpg", data=payload).json()["data"][
        "url"
    ]
    second = _upload(client, scene="blog_cover", filename="same.jpg", data=payload).json()["data"][
        "url"
    ]

    assert first != second
    assert re.search(r"/[0-9a-f]{32}\.webp$", first)


def test_svg_upload_is_sanitized(client: TestClient) -> None:
    """SVG 里的脚本载体必须在落盘前剥掉（存储型 XSS 收口）。"""
    setup_account(client)
    svg = (
        b'<?xml version="1.0"?>'
        b'<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink">'
        b"<script>alert(1)</script>"
        b'<rect width="10" height="10" onload="alert(2)" />'
        b'<a xlink:href="javascript:alert(3)"><text>x</text></a>'
        b"</svg>"
    )

    body = _upload(client, scene="beian_icon", filename="evil.svg", data=svg).json()

    assert body["code"] == 0
    stored = _disk_path(body["data"]["url"]).read_bytes()
    assert b"<script" not in stored
    assert b"onload" not in stored
    assert b"javascript:" not in stored
    # 正常内容不受影响
    assert b"<rect" in stored
    assert b"<text>" in stored


def test_uploads_responses_carry_csp(client: TestClient) -> None:
    """/uploads 静态响应必须带 CSP：即便清洗有遗漏，sandbox 也禁掉脚本执行。"""
    setup_account(client)
    svg = b'<svg xmlns="http://www.w3.org/2000/svg"></svg>'
    url = _upload(client, scene="beian_icon", filename="c.svg", data=svg).json()["data"]["url"]

    response = client.get(url)

    assert response.status_code == 200
    assert response.headers["content-security-policy"] == (
        "default-src 'none'; style-src 'unsafe-inline'; sandbox"
    )
    assert response.headers["x-content-type-options"] == "nosniff"


def test_svg_sanitizer_is_idempotent() -> None:
    """清洗结果再洗一遍不变（白名单重建天然收敛）。"""
    from app.modules.upload.service import _sanitize_svg

    payload = (
        b'<svg xmlns="http://www.w3.org/2000/svg"><script>alert(1)</script>'
        b'<rect width="4" height="4" onmouseover="alert(2)"/></svg>'
    )
    cleaned = _sanitize_svg(payload)

    assert b"<script" not in cleaned
    assert b"onmouseover" not in cleaned
    assert _sanitize_svg(cleaned) == cleaned


def test_svg_upload_rejects_malformed_xml(client: TestClient) -> None:
    """拼不出来的「标签」不是合法 XML，直接拒收——浏览器按 XML 解析也显示不出来。"""
    setup_account(client)

    body = _upload(
        client,
        scene="beian_icon",
        filename="broken.svg",
        data=b"<scr<script>ipt>alert(1)</script><svg></svg>",
    ).json()

    assert body["code"] == 10001


def test_svg_upload_strips_script_vectors_regex_would_miss(client: TestClient) -> None:
    """正则挡不住的几类写法（自闭合事件、foreignObject、<set>、DOCTYPE）。"""
    setup_account(client)
    svg = (
        b'<svg xmlns="http://www.w3.org/2000/svg" onload="alert(1)">'
        b"<foreignObject><body><script>alert(2)</script></body></foreignObject>"
        b'<set attributeName="onload" to="alert(3)"/>'
        b'<rect width="2" height="2"/>'
        b"</svg>"
    )

    body = _upload(client, scene="beian_icon", filename="evil2.svg", data=svg).json()

    assert body["code"] == 0
    stored = _disk_path(body["data"]["url"]).read_text()
    assert "script" not in stored.lower()
    assert "onload" not in stored.lower()
    assert "foreignobject" not in stored.lower()
    assert "<rect" in stored


def test_svg_upload_rejects_doctype_entity(client: TestClient) -> None:
    """DOCTYPE 实体是 XXE / 实体膨胀的载体，defusedxml 直接拒绝。"""
    setup_account(client)
    svg = (
        b'<?xml version="1.0"?>'
        b'<!DOCTYPE svg [<!ENTITY xxe SYSTEM "file:///etc/passwd">]>'
        b'<svg xmlns="http://www.w3.org/2000/svg"><text>&xxe;</text></svg>'
    )

    body = _upload(client, scene="beian_icon", filename="xxe.svg", data=svg).json()

    assert body["code"] == 10001
    assert "SVG" in body["message"]


def test_svg_strips_data_svg_href_and_style_url(client: TestClient) -> None:
    """``data:image/svg+xml`` 嵌套载体与 ``style="...url(...)"`` 必须剥离。"""
    setup_account(client)
    svg = (
        b'<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink">'
        b'<image xlink:href="data:image/svg+xml;base64,PHN2Zy8+" width="10" height="10"/>'
        b'<rect width="10" height="10" style="background:url(https://evil.example/a)"/>'
        b'<image xlink:href="data:image/png;base64,iVBORw0KGgo=" width="4" height="4"/>'
        b"</svg>"
    )

    body = _upload(client, scene="beian_icon", filename="nested.svg", data=svg).json()

    assert body["code"] == 0
    stored = _disk_path(body["data"]["url"]).read_text()
    assert "data:image/svg+xml" not in stored
    assert "url(" not in stored
    assert "data:image/png;base64" in stored


# ---------------- 解压炸弹 / 动图帧数 / 超大图 ----------------


def _gif_bytes(frames: int, size: int = 16) -> bytes:
    """构造多帧 GIF。

    用 RGB 而不是 P 模式：P 模式下 Pillow 会按调色板比较相邻帧，
    内容"看起来一样"时会被合并掉，帧数对不上。
    """
    images = [
        Image.new("RGB", (size, size), (index * 7 % 256, index * 13 % 256, index * 29 % 256))
        for index in range(frames)
    ]
    buffer = io.BytesIO()
    images[0].save(
        buffer, format="GIF", save_all=True, append_images=images[1:], duration=40, loop=0
    )
    return buffer.getvalue()


def test_animated_gif_over_frame_cap_is_rejected(client: TestClient) -> None:
    """几百帧的动图能占满一个 worker：每帧都要解码 + 缩放 + 编码。"""
    from app.modules.upload.service import MAX_ANIMATED_FRAMES

    setup_account(client)
    response = _upload(
        client,
        scene="blog_image",
        filename="big.gif",
        data=_gif_bytes(MAX_ANIMATED_FRAMES + 2),
        content_type="image/gif",
    )

    assert response.status_code == 400
    assert "动图帧数过多" in response.json()["message"]


def test_oversized_image_is_rejected(client: TestClient, monkeypatch) -> None:
    """像素数超过 MAX_IMAGE_PIXELS 时返回 400 而不是 500。

    构造一张真·上亿像素的图不现实（内存先炸），把上限调到 1 像素验证分支即可。
    """
    from app.modules.upload import service

    monkeypatch.setattr(service.Image, "MAX_IMAGE_PIXELS", 1)
    setup_account(client)

    response = _upload(
        client,
        scene="blog_cover",
        filename="bomb.png",
        data=_image_bytes("PNG", (64, 64)),
        content_type="image/png",
    )

    assert response.status_code == 400
    assert "像素过多" in response.json()["message"]
