"""生活分享模块请求 / 响应模型。

关于 500 字：规划书 9.5 把「超过 500 字提示是否改为博客」定义为**前端提示**，
不是后端硬限制——分享与博客的边界靠产品手段固化，而非拒绝请求。
因此这里的 ``MAX_CONTENT`` 只是一个宽松的防滥用上限。
"""

from __future__ import annotations

from pydantic import BaseModel, Field, field_validator, model_validator

# 宽松上限（规划书未规定；500 字是前端提示阈值）
MAX_CONTENT_LENGTH = 5000
# 图片数量上限（九宫格）
MAX_IMAGES = 9
MAX_MOOD_LENGTH = 32


def _validate_image_urls(value: list[str]) -> list[str]:
    for url in value:
        if not url.startswith("/") and not url.startswith("http"):
            raise ValueError("图片必须是站内路径（/ 开头）或完整 URL")
    return value


class ShareCreate(BaseModel):
    content: str = Field(default="", max_length=MAX_CONTENT_LENGTH)
    images: list[str] = Field(default_factory=list, max_length=MAX_IMAGES)
    mood: str | None = Field(default=None, max_length=MAX_MOOD_LENGTH)

    @field_validator("images")
    @classmethod
    def _check_images(cls, value: list[str]) -> list[str]:
        return _validate_image_urls(value)

    @model_validator(mode="after")
    def _require_content_or_image(self) -> ShareCreate:
        if not self.content.strip() and not self.images:
            raise ValueError("内容与图片至少填写一项")
        return self


class ShareUpdate(BaseModel):
    """部分更新；未传的字段保持不变。"""

    content: str | None = Field(default=None, max_length=MAX_CONTENT_LENGTH)
    images: list[str] | None = Field(default=None, max_length=MAX_IMAGES)
    mood: str | None = Field(default=None, max_length=MAX_MOOD_LENGTH)

    @field_validator("images")
    @classmethod
    def _check_images(cls, value: list[str] | None) -> list[str] | None:
        if value is None:
            return None
        return _validate_image_urls(value)


class ShareOut(BaseModel):
    id: int
    content: str
    images: list[str] = Field(default_factory=list)
    mood: str | None = None
    created_at: str | None = None
