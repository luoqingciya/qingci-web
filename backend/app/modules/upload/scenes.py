"""上传场景定义（规划书 3.4）。

每个 scene 声明：允许的扩展名、大小上限、落盘目录模板，以及是否做 WebP 转换与缩略图。

**校验策略**：扩展名只用于快速拒绝，真正的判据是内容——位图交给 Pillow 实际打开，
SVG 检查是否为 XML/SVG 文本。仅凭扩展名或 Content-Type 放行是不安全的。

**带上下文的场景**：``path_template`` 可引用调用方通过 ``context`` 传入的占位符，
例如 ``proctor_snapshot`` 的 ``proctor/{exam_id}/{submission_id}``。
"""

from __future__ import annotations

from dataclasses import dataclass, field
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
    （``IMAGE_MAX_EDGE`` / ``IMAGE_QUALITY``）。

    ``quality_ladder`` 与 ``max_output_bytes`` 用于「体积优先」场景：
    按 ``quality_ladder`` 依次编码，取第一个不超过 ``max_output_bytes`` 的结果；
    若全部超限，则退回阶梯末位（已是最省）并照常保存，不因体积拒收考生抓拍。
    """

    kind: UploadKind
    extensions: frozenset[str]
    max_bytes: int
    path_template: str
    max_edge: int | None = None
    quality: int | None = None
    thumbnail: bool = False
    #: 质量降级阶梯，仅 IMAGE 且设置了 max_output_bytes 时生效
    quality_ladder: tuple[int, ...] = field(default_factory=tuple)
    #: 目标输出体积（字节）
    max_output_bytes: int | None = None
    #: WebP 编码压缩档位（0–6，抓拍高频并发场景用 4 减半 CPU 耗时）
    webp_method: int = 6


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
    "site_background": SceneSpec(
        # 站点背景图：整页铺底，因此体积上限比正文插图更宽
        kind=UploadKind.IMAGE,
        extensions=frozenset({"jpg", "jpeg", "png", "webp"}),
        max_bytes=12 * _MB,
        path_template="site/{year}/{month}",
        # 背景要铺满视口，长边放宽到 2560；不生成缩略图（用不上）
        max_edge=2560,
        quality=82,
        thumbnail=False,
    ),
    "site_icon": SceneSpec(
        # 站点图标（favicon）：浏览器标签页用。保持原格式——转成 WebP 后部分浏览器
        # 不认 favicon；png/svg/ico 都交给 Pillow 实际打开校验（RAW 分支）。
        kind=UploadKind.RAW,
        extensions=frozenset({"png", "svg", "ico"}),
        max_bytes=200 * _KB,
        path_template="site/icon",
    ),
    "proctor_snapshot": SceneSpec(
        # 考生端 canvas 抓拍：640×360 起步、质量 0.5、目标 ≤30KB（规划书 5.6）
        # 200KB 是「上传体积」上限（规划书 3.4 scene 表），30KB 是压缩目标，
        # 二者不是一回事：先按 200KB 拒收异常大包，再压缩到 30KB 以内。
        kind=UploadKind.IMAGE,
        extensions=frozenset({"jpg", "jpeg", "png", "webp"}),
        max_bytes=200 * _KB,
        path_template="proctor/{exam_id}/{submission_id}",
        max_edge=640,
        quality=50,
        thumbnail=False,
        quality_ladder=(50, 40, 35),
        max_output_bytes=30 * _KB,
        webp_method=4,
    ),
}

# 缩略图长边（规划书 3.4）
THUMBNAIL_MAX_EDGE = 400

# 单人单场抓拍数量上限（规划书 5.6）
PROCTOR_SNAPSHOT_LIMIT = 30


def format_size(num_bytes: int) -> str:
    """把字节数格式化为易读文本，用于错误提示。"""
    if num_bytes >= _MB:
        return f"{num_bytes / _MB:g}MB"
    if num_bytes >= _KB:
        return f"{num_bytes / _KB:g}KB"
    return f"{num_bytes}B"
