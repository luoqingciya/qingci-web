"""统一上传处理（规划书 3.4）。

流程：校验 scene/格式/大小 → 图片转 WebP 压缩并生成缩略图 → UUID 文件名 →
落盘 → 返回 URL。

**动图处理**：GIF 动图尝试转成动图 WebP（保留帧与循环），转换失败时回退为原样保存，
以免丢失动画。这是对「统一转 WebP」的一处有意例外，已在 docs/dev-guide.md 记录。
"""

from __future__ import annotations

import asyncio
import uuid
from collections.abc import Callable
from datetime import datetime
from io import BytesIO
from pathlib import Path
from typing import Any

from fastapi import UploadFile
from loguru import logger
from PIL import Image, UnidentifiedImageError

from app.core import accel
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

# 「解压炸弹」防护：Pillow 在像素数超过该值时抛 DecompressionBombError
# （超过一半只告警）。
# 定在 6400 万像素：4800 万像素的手机原图（8000×6000）要能正常传，
# 而 10000×10000 这种「几 KB 的文件解出 3 亿像素」的炸弹会被挡下。
MAX_IMAGE_PIXELS = 64_000_000
# 动图帧数上限：每帧都要解码 + 缩放 + 编码，几百帧的 GIF 足以把 worker 拖住几十秒
MAX_ANIMATED_FRAMES = 60

# 这个上限是进程级设置，放在模块加载时设置一次
Image.MAX_IMAGE_PIXELS = MAX_IMAGE_PIXELS


WEBP_MIME = "image/webp"
_CHUNK_SIZE = 64 * 1024
_SVG_MARKERS = (b"<svg", b"<?xml")


def _sanitize_svg(data: bytes) -> bytes:
    """按白名单重建 SVG（由 Rust `qingci_accel` 实现）；无法解析则抛 400。"""
    try:
        return accel.sanitize_svg(data)
    except ValueError as exc:
        raise BizError(ErrorCode.PARAM_INVALID, str(exc)) from exc


def _extension(filename: str | None) -> str:
    if not filename or "." not in filename:
        return ""
    return filename.rsplit(".", 1)[-1].lower()


async def read_limited(upload: UploadFile, max_bytes: int) -> bytes:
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


_read_limited = read_limited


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


def _encode_webp(image: Image.Image, quality: int, *, method: int = 6) -> bytes:
    buffer = BytesIO()
    image.save(buffer, format="WEBP", quality=quality, method=method)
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
    except Image.DecompressionBombError as exc:
        raise BizError(
            ErrorCode.PARAM_INVALID, "图片像素过多（疑似解压炸弹），请缩小后再上传"
        ) from exc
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


def _might_be_animated(extension: str, data: bytes) -> bool:
    return (
        extension in {"gif", "webp"}
        or data[:6] in (b"GIF87a", b"GIF89a")
        or (data[:4] == b"RIFF" and b"ANIM" in data[:128])
    )


def _process_static_rust(
    data: bytes,
    *,
    max_edge: int,
    qualities: tuple[int, ...],
    max_output_bytes: int | None,
    thumb_max_edge: int | None,
    max_pixels: int,
) -> tuple[bytes, bytes | None, int]:
    try:
        return accel.process_static_image(
            data,
            max_edge=max_edge,
            qualities=qualities,
            max_output_bytes=max_output_bytes,
            thumb_max_edge=thumb_max_edge,
            max_pixels=max_pixels,
        )
    except accel.AccelImageBombError as exc:
        raise BizError(
            ErrorCode.PARAM_INVALID, "图片像素过多（疑似解压炸弹），请缩小后再上传"
        ) from exc
    except accel.AccelInvalidImageError as exc:
        raise BizError(ErrorCode.PARAM_INVALID, "文件不是有效的图片或图片已损坏") from exc


def _store_image(
    spec: SceneSpec,
    data: bytes,
    directory: Path,
    stem: str,
    extension: str,
) -> dict[str, Any]:
    from app.core.runtime_settings import effective_upload_config

    _, eff_edge, eff_quality = effective_upload_config()
    max_edge = spec.max_edge or eff_edge
    quality = spec.quality or eff_quality
    qualities = spec.quality_ladder or (quality,)
    max_pixels = (
        int(Image.MAX_IMAGE_PIXELS) if Image.MAX_IMAGE_PIXELS is not None else MAX_IMAGE_PIXELS
    )
    thumb_edge = THUMBNAIL_MAX_EDGE if spec.thumbnail else None

    if not _might_be_animated(extension, data):
        encoded, thumb_bytes, used_quality = _process_static_rust(
            data,
            max_edge=max_edge,
            qualities=qualities,
            max_output_bytes=spec.max_output_bytes,
            thumb_max_edge=thumb_edge,
            max_pixels=max_pixels,
        )
    else:
        thumb_bytes = None
        try:
            with Image.open(BytesIO(data)) as image:
                image.load()
                frames = _frame_count(image)
                if frames > MAX_ANIMATED_FRAMES:
                    raise BizError(
                        ErrorCode.PARAM_INVALID,
                        f"动图帧数过多（{frames} 帧），上限 {MAX_ANIMATED_FRAMES} 帧",
                    )
                animated = bool(getattr(image, "is_animated", False)) and frames > 1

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
                    if spec.thumbnail:
                        image.seek(0)
                        thumb_bytes = _encode_webp(
                            _resize_to_edge(_normalize_mode(image.copy()), THUMBNAIL_MAX_EDGE),
                            used_quality,
                            method=spec.webp_method,
                        )
                else:
                    encoded, thumb_bytes, used_quality = _process_static_rust(
                        data,
                        max_edge=max_edge,
                        qualities=qualities,
                        max_output_bytes=spec.max_output_bytes,
                        thumb_max_edge=thumb_edge,
                        max_pixels=max_pixels,
                    )
        except Image.DecompressionBombError as exc:
            raise BizError(
                ErrorCode.PARAM_INVALID, "图片像素过多（疑似解压炸弹），请缩小后再上传"
            ) from exc
        except (UnidentifiedImageError, OSError) as exc:
            raise BizError(ErrorCode.PARAM_INVALID, "文件不是有效的图片或图片已损坏") from exc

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

    # 场景上限与全局上限（支持后台热配置覆盖）取较小值
    from app.core.runtime_settings import effective_upload_config

    eff_max_mb, _, _ = effective_upload_config()
    max_bytes = min(spec.max_bytes, eff_max_mb * 1024 * 1024)
    data = await _read_limited(upload, max_bytes)

    now = utc_now()
    directory = _resolve_directory(spec, now, context)
    stem = uuid.uuid4().hex

    # 下面每一步都是**阻塞**的：mkdir、Pillow 解码/编码、SVG 正则、写盘。
    # 一次 4MB 的 JPEG 转 WebP 在弱一点的机器上要 300~800ms，直接在事件循环里跑
    # 会把这台 worker 上所有请求（包括别人的考试心跳）一起卡住——必须丢进线程池。
    await asyncio.to_thread(directory.mkdir, parents=True, exist_ok=True)

    if spec.kind is UploadKind.IMAGE:
        return await asyncio.to_thread(_store_image, spec, data, directory, stem, extension)

    if not await asyncio.to_thread(_valid_raw_content, extension, data):
        raise BizError(ErrorCode.PARAM_INVALID, f"文件内容与 .{extension} 格式不符")
    if extension == "svg":
        data = await asyncio.to_thread(_sanitize_svg, data)
    return await asyncio.to_thread(_store_raw, directory, stem, extension, data)
