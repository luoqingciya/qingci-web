"""上传场景定义（规划书 3.4）。

每个 scene 声明：允许的扩展名、大小上限、落盘目录模板，以及是否做 WebP 转换与缩略图。

**校验策略**：扩展名只用于快速拒绝，真正的判据是内容——位图交给 Pillow 实际打开，
SVG 检查是否为 XML/SVG 文本。仅凭扩展名或 Content-Type 放行是不安全的。

**未实现的 scene**：``exam_import`` 与 ``proctor_snapshot`` 需要 ``exam_id`` /
``submission_id`` 参与路径，属 P6/P7 考试模块，届时在此追加并复用同一套处理流程。
"""

from __future__ import annotations

from dataclasses import dataclass
from enum import StrEnum

_KB = 1024
_MB = 1024 * _KB


class UploadKind(StrEnum):
    """处理方式。"""

    IMAGE = "image"
    """位图：统一转 WebP 压缩，可选生成缩略图。"""

    RAW = "raw"
    """原样保存：官方备案图标（png/svg）等不应被转换的文件。"""


@dataclass(frozen=True, slots=True)
class SceneSpec:
    """单个上传场景的规则。

    ``max_edge`` / ``quality`` 为 ``None`` 时使用全局配置
    （``IMAGE_MAX_EDGE`` / ``IMAGE_QUALITY``）。规划书只为「屏幕抓拍」规定了
    640×360 与质量 0.5 这类例外，该场景属 P7，届时在此覆盖。
    """

    kind: UploadKind
    extensions: frozenset[str]
    max_bytes: int
    path_template: str
    max_edge: int | None = None
    quality: int | None = None
    thumbnail: bool = False


SCENES: dict[str, SceneSpec] = {
    "blog_cover": SceneSpec(
        kind=UploadKind.IMAGE,
        extensions=frozenset({"jpg", "jpeg", "png", "webp"}),
        max_bytes=5 * _MB,
        path_template="blog/{year}/{month}",
        thumbnail=True,
    ),
    "blog_image": SceneSpec(
        kind=UploadKind.IMAGE,
        extensions=frozenset({"jpg", "jpeg", "png", "webp", "gif"}),
        max_bytes=10 * _MB,
        path_template="blog/{year}/{month}",
        thumbnail=True,
    ),
    "share_image": SceneSpec(
        kind=UploadKind.IMAGE,
        extensions=frozenset({"jpg", "jpeg", "png", "webp"}),
        max_bytes=10 * _MB,
        path_template="share/{year}/{month}",
        thumbnail=True,
    ),
    "beian_icon": SceneSpec(
        # 公安备案图标是官方标识，转 WebP 会改变其形态与用途，故原样保存
        kind=UploadKind.RAW,
        extensions=frozenset({"png", "svg"}),
        max_bytes=200 * _KB,
        path_template="beian",
    ),
}

# 缩略图长边（规划书 3.4）
THUMBNAIL_MAX_EDGE = 400


def format_size(num_bytes: int) -> str:
    """把字节数格式化为易读文本，用于错误提示。"""
    if num_bytes >= _MB:
        return f"{num_bytes / _MB:g}MB"
    if num_bytes >= _KB:
        return f"{num_bytes / _KB:g}KB"
    return f"{num_bytes}B"
