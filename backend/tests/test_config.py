"""配置加载：``.env`` 留空的处理。

``.env`` 里写 ``API_DOCS_ENABLED=``（等号后留空）是最自然的「留空」写法，
但 ``python-dotenv`` 会把它读成空字符串 ``""`` 而不是 ``None``。若不处理：

* ``bool | None`` 字段会抛 ``bool_parsing``，**整个应用起不来**
  （2026-10-13 线上容器就是这么 crash-loop 的）；
* ``str | None`` 字段会静默变成 ``""``，``is None`` 判断全部失准。

修复方式见 ``Settings._drop_blank_env``：校验前把留空键删掉，让字段回落默认值。
"""

from __future__ import annotations

import pytest
from pydantic import ValidationError

from app.core.config import Settings

# 必填字段的最小可用取值，业务无关，只为让 Settings 能构造出来
REQUIRED = {
    "SECRET_KEY": "0123456789abcdef0123456789abcdef",
    "DATABASE_URL": "mysql+asyncmy://u:p@127.0.0.1:3306/qingci_web",
    "RP_ID": "localhost",
    "RP_ORIGIN": "http://localhost:5173",
    "FERNET_KEY": "Zm9vYmFyZm9vYmFyZm9vYmFyZm9vYmFyZm9vYmFyZm9v",
    "MEILI_MASTER_KEY": "test-master-key",
    "SITE_DOMAIN": "localhost:5173",
}


def _make(**overrides: object) -> Settings:
    return Settings(**{**REQUIRED, **overrides})  # type: ignore[arg-type]


# ---------- 本次线上报错的直接回归 ----------


@pytest.mark.parametrize("field", ["API_DOCS_ENABLED", "EXPOSE_ERROR_DETAIL"])
def test_blank_bool_field_falls_back_to_none(field: str) -> None:
    """留空的布尔开关不该报错，而是折成 ``None``（表示「跟随环境」）。"""
    settings = _make(**{field: ""})

    assert getattr(settings, field) is None


def test_blank_bool_in_production_disables_docs_and_detail() -> None:
    """生产环境留空 = 关掉 /docs 与错误 detail（安全默认值）。"""
    settings = _make(APP_ENV="production", API_DOCS_ENABLED="", EXPOSE_ERROR_DETAIL="")

    assert settings.is_production is True
    assert settings.api_docs_enabled is False
    assert settings.expose_error_detail is False


def test_blank_bool_in_development_enables_docs_and_detail() -> None:
    """开发环境留空 = 打开，方便调试。"""
    settings = _make(APP_ENV="development", API_DOCS_ENABLED="", EXPOSE_ERROR_DETAIL="")

    assert settings.api_docs_enabled is True
    assert settings.expose_error_detail is True


# ---------- 可选字符串 ----------


@pytest.mark.parametrize("field", ["AI_API_KEY", "AI_BASE_URL", "AI_MODEL", "SITE_URL"])
def test_blank_optional_str_becomes_none(field: str) -> None:
    """可选的 ``str | None`` 留空必须是 ``None``，不能是空字符串。"""
    settings = _make(**{field: ""})

    assert getattr(settings, field) is None


@pytest.mark.parametrize("field", ["AI_API_KEY", "API_DOCS_ENABLED"])
def test_whitespace_only_is_treated_as_blank(field: str) -> None:
    """纯空格等同于留空——手抖敲了空格不该让配置失败。"""
    settings = _make(**{field: "   "})

    assert getattr(settings, field) is None


# ---------- 显式取值不受影响 ----------


@pytest.mark.parametrize(
    ("raw", "expected"),
    [("true", True), ("True", True), ("1", True), ("false", False), ("0", False)],
)
def test_explicit_bool_still_wins(raw: str, expected: bool) -> None:
    """留空归一化不能把显式配置也吃掉。"""
    assert _make(API_DOCS_ENABLED=raw).API_DOCS_ENABLED is expected


def test_explicit_false_overrides_dev_default() -> None:
    """开发环境显式写 false 时，派生属性必须尊重它，不能回落到「开发默认开」。"""
    settings = _make(APP_ENV="development", API_DOCS_ENABLED="false")

    assert settings.api_docs_enabled is False


def test_non_blank_values_are_preserved() -> None:
    settings = _make(AI_API_KEY="sk-abc", SITE_URL="https://example.com/")

    assert settings.AI_API_KEY == "sk-abc"
    assert settings.SITE_URL == "https://example.com/"


# ---------- 有实际默认值的字段必须能回落 ----------


def test_blank_field_with_real_default_falls_back_to_that_default() -> None:
    """``APP_ENV`` 默认是 ``development``。

    留空若被折成 ``None`` 而非删除，会覆盖掉默认值并抛 ``literal_error``；
    必须是「删除」才能正确回落。
    """
    assert _make(APP_ENV="").APP_ENV == "development"


def test_blank_log_level_falls_back_to_info() -> None:
    assert _make(LOG_LEVEL="").LOG_LEVEL == "INFO"


def test_blank_numeric_with_default_falls_back() -> None:
    assert _make(SESSION_EXPIRE_DAYS="", MEILI_TIMEOUT="").SESSION_EXPIRE_DAYS == 7


# ---------- 必填字段留空要给出「缺失」而不是类型错误 ----------


@pytest.mark.parametrize("field", sorted(REQUIRED))
def test_blank_required_field_reports_missing(field: str) -> None:
    """必填项留空时报 ``missing``，比 ``bool_parsing`` 之类的类型错误好懂。"""
    data = {"MEILI_ENABLED": True, **REQUIRED, field: ""}

    with pytest.raises(ValidationError) as excinfo:
        Settings(**data)  # type: ignore[arg-type]

    assert field in str(excinfo.value)


# ---------- 完整生产 .env 场景（含多处留空） ----------


def test_production_env_with_blanks_loads_entirely() -> None:
    """一次把生产 .env 里常见的留空项都放上，确保整体能装配。"""
    settings = _make(
        APP_ENV="production",
        LOG_LEVEL="INFO",
        EXPOSE_ERROR_DETAIL="",
        API_DOCS_ENABLED="",
        AI_ENABLED="false",
        AI_API_KEY="",
        AI_BASE_URL="",
        AI_MODEL="",
        SITE_DOMAIN="admin.example.com",
        SITE_URL="",
        CORS_ORIGINS="https://admin.example.com",
    )

    assert settings.is_production is True
    assert settings.api_docs_enabled is False
    assert settings.expose_error_detail is False
    assert settings.AI_API_KEY is None
    # SITE_URL 留空 → 由 SITE_DOMAIN 推导出 https 地址（生产）
    assert settings.site_url == "https://admin.example.com"
    assert settings.cors_origin_list == ["https://admin.example.com"]


@pytest.mark.parametrize(
    ("field", "dev_value"),
    [
        ("SECRET_KEY", "Y7GzZOIHzLd6uFjAC5z5gTflZsMcDhkSBhE0ptnEFk6vK73kid42ioLXLvYWmLvV"),
        ("FERNET_KEY", "OwWohHO7AW8hfA0TK6RM8Z_SmJuXkTTjaT14RLqUzB4="),
        ("MEILI_MASTER_KEY", "fZdpIvYKmVCU-BMwMEXKp7H1uvA-oqS3"),
    ],
)
def test_production_rejects_dev_default_secrets(field: str, dev_value: str) -> None:
    """生产环境禁止直接使用 .env.dev 中的公开默认密钥。"""
    with pytest.raises(ValidationError, match="默认密钥"):
        _make(APP_ENV="production", **{field: dev_value})


def test_blank_meili_master_key_allowed_when_meili_disabled() -> None:
    """关闭搜索（MEILI_ENABLED=false）时，MEILI_MASTER_KEY 留空可以正常启动。"""
    settings = _make(MEILI_ENABLED="false", MEILI_MASTER_KEY="")
    assert settings.MEILI_ENABLED is False
    assert settings.MEILI_MASTER_KEY == ""
