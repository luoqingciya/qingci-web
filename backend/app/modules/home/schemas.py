"""首页模块请求 / 响应模型。

API 形状与 ``site_config`` 表字段一一对应（扁平结构），便于前后端对齐与排查。

公开视图 ``SiteConfigPublic`` **不含** ``about_content``：关于页内容较长且独立成页，
由 ``GET /api/home/about`` 单独提供，避免首页壳子接口携带大字段。
"""

from __future__ import annotations

from typing import Any

from pydantic import BaseModel, Field, field_validator

# 公安备案链接默认值
DEFAULT_ICP_LINK = "https://beian.miit.gov.cn/"
DEFAULT_POLICE_LINK = "https://beian.mps.gov.cn/"

MAX_HERO_IMAGES = 10
MAX_SOCIAL_LINKS = 10


class SocialLink(BaseModel):
    """页脚社交链接。"""

    name: str = Field(min_length=1, max_length=32)
    url: str = Field(min_length=1, max_length=255)


class SiteConfigUpdate(BaseModel):
    """更新站点配置。全部字段可选，只更新传入的字段。"""

    site_name: str | None = Field(default=None, min_length=1, max_length=64)
    tagline: str | None = Field(default=None, max_length=255)
    hero_images: list[str] | None = Field(default=None, max_length=MAX_HERO_IMAGES)
    about_content: str | None = None
    footer_text: str | None = Field(default=None, max_length=255)
    social_links: list[SocialLink] | None = Field(default=None, max_length=MAX_SOCIAL_LINKS)

    icp_enabled: bool | None = None
    icp_number: str | None = Field(default=None, max_length=64)
    icp_link: str | None = Field(default=None, max_length=255)

    police_enabled: bool | None = None
    police_number: str | None = Field(default=None, max_length=64)
    police_link: str | None = Field(default=None, max_length=255)
    police_icon: str | None = Field(default=None, max_length=255)

    @field_validator("hero_images")
    @classmethod
    def _check_hero_images(cls, value: list[str] | None) -> list[str] | None:
        if value is None:
            return None
        for url in value:
            if not url.startswith("/") and not url.startswith("http"):
                raise ValueError("hero_images 必须是站内路径（/ 开头）或完整 URL")
        return value


class SiteConfigPublic(BaseModel):
    """站点配置公开视图（首页壳子 + 页脚所需字段）。"""

    site_name: str
    tagline: str | None = None
    hero_images: list[Any] = Field(default_factory=list)
    footer_text: str | None = None
    social_links: list[Any] = Field(default_factory=list)

    icp_enabled: bool = False
    icp_number: str | None = None
    icp_link: str | None = None

    police_enabled: bool = False
    police_number: str | None = None
    police_link: str | None = None
    police_icon: str | None = None

    updated_at: str | None = None


class AboutResponse(BaseModel):
    """关于页内容。"""

    about_content: str = ""
    updated_at: str | None = None
