"""统一上传处理（规划书 3.4）。

流程：校验 scene/格式/大小 → 图片转 WebP 压缩并生成缩略图 → UUID 文件名 →
落盘 → 返回 URL。

**动图处理**：GIF 动图尝试转成动图 WebP（保留帧与循环），转换失败时回退为原样保存，
以免丢失动画。这是对「统一转 WebP」的一处有意例外，已在 docs/dev-guide.md 记录。
"""

from __future__ import annotations

import re
import uuid
from collections.abc import Callable
from datetime import datetime
from io import BytesIO
from pathlib import Path
from typing import Any

from fastapi import UploadFile
from loguru import logger
from PIL import Image, UnidentifiedImageError

from app.core.config import settings
from app.core.errors import BizError, ErrorCode
from app.core.utils import utc_now
from app.modules.upload.scenes import (
    SCENES,
    THUMBNAIL_MAX_EDGE,
    SceneSpec,
    UploadKind,
    format_size,
)

WEBP_MIME = "image/webp"
_CHUNK_SIZE = 64 * 1024
_SVG_MARKERS = (b"<svg", b"<?xml")

# SVG 是 XML 文本，浏览器会按 SVG 文档执行其中的脚本——直接以 image/svg+xml
# 原样落盘 + 直服，等于给站点 origin 开了存储型 XSS。这里不引入 sanitizer 依赖，
# 用四条正则把已知的脚本载体剥掉：<script>、<foreignObject>（可内嵌 HTML）、
# on* 事件属性、javascript:/data: 危险 URL。配合 main.py 给 /uploads 响应
# 加的 CSP（sandbox 禁脚本）形成双保险；上传面仅限登录管理员，此深度足够。
_SVG_SCRIPT_RE = re.compile(r"<script\b[^>]*>.*?</script\s*>|<script\b[^>]*/>", re.IGNORECASE | re.DOTALL)
_SVG_FOREIGN_RE = re.compile(r"<foreignobject\b[^>]*>.*?</foreignobject\s*>", re.IGNORECASE | re.DOTALL)
_SVG_EVENT_RE = re.compile(r"\son[a-z]+\s*=\s*(?:\"[^\"]*\"|'[^']*'|[^\s>]+)", re.IGNORECASE)
_SVG_DANGEROUS_URL_RE = re.compile(
    r"\b(?:xlink:)?href\s*=\s*(?:\"[^\"]*(?:javascript:|data:text/html)[^\"]*\""
    r"|'[^']*(?:javascript:|data:text/html)[^']*')",
    re.IGNORECASE,
)


def _sanitize_svg(data: bytes) -> bytes:
    """剥离 SVG 中的脚本载体，返回清洗后的字节。

    单遍删除有「删完拼出新标签」的理论绕过（如 ``<scr<script>ipt>`` 一类嵌套），
    因此循环清洗直到结果不再变化；上限 5 轮防构造出超长嵌套拖慢请求。
    """
    try:
        text = data.decode("utf-8")
    except UnicodeDecodeError:
        # 非 UTF-8 的「SVG」本就过不了 _valid_raw_content 的语义校验，
        # 这里按 latin-1 兜底解码，正则照样能剥掉 ASCII 形态的脚本
        text = data.decode("latin-1")
    for _ in range(5):
        cleaned = _SVG_SCRIPT_RE.sub("", text)
        cleaned = _SVG_FOREIGN_RE.sub("", cleaned)
        cleaned = _SVG_EVENT_RE.sub("", cleaned)
        cleaned = _SVG_DANGEROUS_URL_RE.sub("", cleaned)
        if cleaned == text:
            break
        text = cleaned
    return text.encode("utf-8")


def _extension(filename: str | None) -> str:
    if not filename or "." not in filename:
        return ""
    return filename.rsplit(".", 1)[-1].lower()


async def _read_limited(upload: UploadFile, max_bytes: int) -> bytes:
    """分块读取，超限立即中断，避免把超大文件整体读进内存。"""
    chunks: list[bytes] = []
    total = 0
    while chunk := await upload.read(_CHUNK_SIZE):
        total += len(chunk)
        if total > max_bytes:
            raise BizError(
                ErrorCode.PARAM_INVALID,
                f"文件超过 {format_size(max_bytes)} 限制",
            )
        chunks.append(chunk)
    if total == 0:
        raise BizError(ErrorCode.PARAM_INVALID, "文件为空")
    return b"".join(chunks)


def _normalize_mode(image: Image.Image) -> Image.Image:
    """统一色彩模式，保证 WebP 编码可处理。"""
    if image.mode in {"RGB", "RGBA"}:
        return image
    if image.mode in {"P", "LA", "PA"}:
        return image.convert("RGBA")
    return image.convert("RGB")


def _resize_to_edge(image: Image.Image, max_edge: int) -> Image.Image:
    """按长边等比缩小；只缩不放。"""
    width, height = image.size
    longest = max(width, height)
    if longest <= max_edge:
        return image
    scale = max_edge / longest
    return image.resize(
        (max(1, round(width * scale)), max(1, round(height * scale))),
        Image.Resampling.LANCZOS,
    )


def _encode_webp(image: Image.Image, quality: int) -> bytes:
    buffer = BytesIO()
    image.save(buffer, format="WEBP", quality=quality, method=6)
    return buffer.getvalue()


def _frame_count(image: Image.Image) -> int:
    """取帧数。

    Pillow 的类型标注里 ``n_frames`` 只存在于具体子类（如 ``GifImageFile``），
    基类 ``Image.Image`` 上没有，因此用 ``getattr`` 兜底。
    """
    return int(getattr(image, "n_frames", 1))


def _encode_animated_webp(image: Image.Image, *, max_edge: int, quality: int) -> bytes:
    frames: list[Image.Image] = []
    for index in range(_frame_count(image)):
        image.seek(index)
        frames.append(_resize_to_edge(_normalize_mode(image.copy()), max_edge))

    buffer = BytesIO()
    frames[0].save(
        buffer,
        format="WEBP",
        quality=quality,
        method=6,
        save_all=True,
        append_images=frames[1:],
        loop=image.info.get("loop", 0),
        duration=image.info.get("duration", 100),
    )
    return buffer.getvalue()


def _url_for(path: Path) -> str:
    """把磁盘路径转成可访问 URL（/uploads/...）。"""
    relative = path.relative_to(settings.upload_path)
    return f"/uploads/{relative.as_posix()}"


def _relative_for(path: Path) -> str:
    """上传根目录下的相对路径，存库用（不依赖 URL 前缀）。"""
    return path.relative_to(settings.upload_path).as_posix()


def _encode_with_ladder(
    encode: Callable[[int], bytes],
    *,
    spec: SceneSpec,
    base_quality: int,
) -> tuple[bytes, int]:
    """按质量阶梯编码，返回 ``(字节, 实际质量)``。

    取第一个不超过 ``spec.max_output_bytes`` 的结果；若整条阶梯都超限，
    则返回末位（已是最省）——抓拍宁可体积略大也不能丢帧。
    未设置 ``quality_ladder`` 时退化为按 ``base_quality`` 编码一次。
    """
    qualities = spec.quality_ladder or (base_quality,)
    encoded = b""
    for quality in qualities:
        encoded = encode(quality)
        if spec.max_output_bytes is None or len(encoded) <= spec.max_output_bytes:
            return encoded, quality
    return encoded, qualities[-1]


def _resolve_directory(spec: SceneSpec, now: datetime, context: dict[str, Any] | None) -> Path:
    """渲染 ``path_template`` 并确保结果落在上传根目录内。"""
    try:
        rendered = spec.path_template.format(
            year=f"{now.year:04d}",
            month=f"{now.month:02d}",
            **(context or {}),
        )
    except KeyError as exc:
        raise BizError(ErrorCode.PARAM_INVALID, f"scene 缺少路径参数：{exc}") from exc

    root = settings.upload_path.resolve()
    directory = (root / rendered).resolve()
    # 占位符由调用方提供，防止 ../ 之类的值把文件写到根目录之外
    if not directory.is_relative_to(root):
        raise BizError(ErrorCode.PARAM_INVALID, "非法的上传路径")
    return directory


def _valid_raw_content(extension: str, data: bytes) -> bool:
    """RAW 场景的内容校验。"""
    if extension == "svg":
        head = data.lstrip()[:64].lower()
        return any(marker in head for marker in _SVG_MARKERS)
    try:
        with Image.open(BytesIO(data)) as image:
            image.load()
    except (UnidentifiedImageError, OSError):
        return False
    return True


def _store_raw(directory: Path, stem: str, extension: str, data: bytes) -> dict[str, Any]:
    target = directory / f"{stem}.{extension}"
    target.write_bytes(data)
    return {
        "url": _url_for(target),
        "path": _relative_for(target),
        "thumb_url": None,
        "size": len(data),
        "mime": _guess_mime(extension),
    }


def _guess_mime(extension: str) -> str:
    return {
        "jpg": "image/jpeg",
        "jpeg": "image/jpeg",
        "png": "image/png",
        "gif": "image/gif",
        "webp": WEBP_MIME,
        "svg": "image/svg+xml",
        "ico": "image/x-icon",
    }.get(extension, "application/octet-stream")


def _store_image(
    spec: SceneSpec,
    data: bytes,
    directory: Path,
    stem: str,
    extension: str,
) -> dict[str, Any]:
    max_edge = spec.max_edge or settings.IMAGE_MAX_EDGE
    quality = spec.quality or settings.IMAGE_QUALITY

    try:
        with Image.open(BytesIO(data)) as image:
            image.load()
            animated = bool(getattr(image, "is_animated", False)) and _frame_count(image) > 1

            if animated:
                try:
                    encoded, used_quality = _encode_with_ladder(
                        lambda q: _encode_animated_webp(image, max_edge=max_edge, quality=q),
                        spec=spec,
                        base_quality=quality,
                    )
                except Exception:
                    logger.warning("动图转 WebP 失败，回退为原格式存储")
                    return _store_raw(directory, stem, extension, data)
            else:
                encoded, used_quality = _encode_with_ladder(
                    lambda q: _encode_webp(_resize_to_edge(_normalize_mode(image), max_edge), q),
                    spec=spec,
                    base_quality=quality,
                )

            thumb_bytes: bytes | None = None
            if spec.thumbnail:
                thumb_source = _normalize_mode(image.copy())
                if animated:
                    # 缩略图取第一帧即可
                    image.seek(0)
                    thumb_source = _normalize_mode(image.copy())
                thumb_bytes = _encode_webp(
                    _resize_to_edge(thumb_source, THUMBNAIL_MAX_EDGE), used_quality
                )
    except UnidentifiedImageError as exc:
        raise BizError(ErrorCode.PARAM_INVALID, "文件不是有效的图片") from exc

    target = directory / f"{stem}.webp"
    target.write_bytes(encoded)

    thumb_url: str | None = None
    if thumb_bytes is not None:
        thumb_path = directory / f"{stem}_thumb.webp"
        thumb_path.write_bytes(thumb_bytes)
        thumb_url = _url_for(thumb_path)

    return {
        "url": _url_for(target),
        "path": _relative_for(target),
        "thumb_url": thumb_url,
        "size": len(encoded),
        "mime": WEBP_MIME,
        "quality": used_quality,
    }


async def save_upload(
    *,
    scene: str,
    upload: UploadFile,
    context: dict[str, Any] | None = None,
) -> dict[str, Any]:
    """校验并保存上传文件，返回 ``{url, thumb_url, size, mime, quality}``。

    ``context`` 用于填充 ``path_template`` 里的额外占位符，
    例如 ``proctor_snapshot`` 需要 ``exam_id`` 与 ``submission_id``。
    """
    spec = SCENES.get(scene)
    if spec is None:
        raise BizError(
            ErrorCode.PARAM_INVALID,
            f"不支持的 scene：{scene}（可选 {', '.join(sorted(SCENES))}）",
        )

    extension = _extension(upload.filename)
    if extension not in spec.extensions:
        allowed = " / ".join(sorted(spec.extensions))
        raise BizError(ErrorCode.PARAM_INVALID, f"{scene} 只允许 {allowed} 格式")

    # 场景上限与全局上限取较小值
    max_bytes = min(spec.max_bytes, settings.UPLOAD_MAX_SIZE_MB * 1024 * 1024)
    data = await _read_limited(upload, max_bytes)

    now = utc_now()
    directory = _resolve_directory(spec, now, context)
    directory.mkdir(parents=True, exist_ok=True)
    stem = uuid.uuid4().hex

    if spec.kind is UploadKind.IMAGE:
        return _store_image(spec, data, directory, stem, extension)

    if not _valid_raw_content(extension, data):
        raise BizError(ErrorCode.PARAM_INVALID, f"文件内容与 .{extension} 格式不符")
    if extension == "svg":
        data = _sanitize_svg(data)
    return _store_raw(directory, stem, extension, data)
