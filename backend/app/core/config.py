"""应用配置。

全项目唯一的配置入口：所有环境变量在此声明，业务代码统一通过 ``settings`` 读取，
禁止在其它模块直接使用 ``os.getenv``。

字段名与 ``.env`` 中的键名严格一一对应（见规划书 3.5 环境变量清单）。
"""

from __future__ import annotations

from functools import lru_cache
from pathlib import Path
from typing import Literal
from urllib.parse import urlsplit

from pydantic import Field, field_validator, model_validator
from pydantic_settings import BaseSettings, SettingsConfigDict

# backend/ 目录：用于把 .env 中的相对路径解析为绝对路径
BACKEND_DIR = Path(__file__).resolve().parents[2]

DEFAULT_CORS_ORIGINS = "http://localhost:5173,http://127.0.0.1:5173"


def _is_blank(value: object) -> bool:
    """判断一个值是否是「留空」（空字符串或纯空白）。"""
    return isinstance(value, str) and not value.strip()


class Settings(BaseSettings):
    """环境变量配置。"""

    model_config = SettingsConfigDict(
        env_file=str(BACKEND_DIR / ".env"),
        env_file_encoding="utf-8",
        extra="ignore",
        case_sensitive=True,
    )

    # ---------- 通用 ----------
    # 官方镜像由网关独占已迁移的路由。直接启动 FastAPI 时保留兼容接口。
    QINGCI_RUST_ROUTES: bool = False
    APP_ENV: Literal["development", "production"] = "development"
    APP_NAME: str = "清辞"
    SECRET_KEY: str = Field(..., min_length=16, description="会话签名密钥")
    #: 初始化站点的引导口令。设置后 ``POST /api/auth/setup`` 必须带上它。
    #:
    #: 刚部署、还没建账号的实例是**完全开放**的：任何人先访问到
    #: ``/auth/setup`` 就能把这个站据为己有。首次部署时在 ``.env`` 里设一个
    #: 随机串、建完账号再删掉即可。留空则不校验（默认，便于本地开发）。
    SETUP_TOKEN: str = ""
    LOG_LEVEL: str = "INFO"

    # 日志时间的显示时区（IANA 名）。
    #
    # ⚠️ **只影响日志显示**：容器默认是 UTC，日志时间会比北京时间少 8 小时，排查时
    # 很容易看错。业务时间**一律存 UTC**（见 `core.utils.utc_now_naive`），与这项无关。
    LOG_TIMEZONE: str = "Asia/Shanghai"
    #: 可选显式日志目录（如 All-in-One 的 `/data/logs`）；留空使用 `backend/logs`
    LOG_DIR: str = ""
    #: 是否额外把日志写入 ``logs/app.log``。
    #: 留空 → 生产关、开发开。生产``--workers 2`` 下两个进程共写一个文件，
    #: 午夜轮转没有跨进程锁会丢日志，交给容器日志驱动更稳。
    LOG_TO_FILE: bool | None = None
    #: 错误响应是否包含 detail（规划书 3.1：生产环境可关闭）。
    #: 留空则跟随环境：开发开、生产关；需要时用环境变量显式覆盖。
    EXPOSE_ERROR_DETAIL: bool | None = None
    #: 是否暴露 /docs 与 /openapi.json。同上，留空则开发开、生产关。
    API_DOCS_ENABLED: bool | None = None

    # ---------- 数据库 ----------
    DATABASE_URL: str = Field(..., description="mysql+asyncmy://user:password@host:3306/qingci_web")
    DB_ECHO: bool = False
    #: 内置数据库自动规整周期（小时），0 表示关闭自动巡检（仍可手动在后台触发）
    DB_MAINTENANCE_INTERVAL_HOURS: int = Field(6, ge=0, le=168)

    # ---------- 认证 ----------
    RP_ID: str = Field(..., description="WebAuthn RP ID：生产 admin.example.com，本地 localhost")
    #: WebAuthn RP 显示名：出现在浏览器 Passkey 选择界面，写用户看得懂的中文。
    RP_NAME: str = "清辞"
    RP_ORIGIN: str = Field(
        ...,
        description="WebAuthn Origin：生产 https://admin.example.com，本地 http://localhost:5173",
    )
    SESSION_EXPIRE_DAYS: int = 7
    #: 会话绝对生命周期上限（天）：即使持续活跃滑动续期，超过该天数也必须重新登录
    SESSION_MAX_AGE_DAYS: int = 30
    #: 验证器 App 里显示的发行方名称。
    TOTP_ISSUER: str = "清辞"
    FERNET_KEY: str = Field(..., description="TOTP secret 加密密钥")

    # ---------- 搜索 ----------
    MEILI_URL: str = "http://127.0.0.1:7700"
    MEILI_MASTER_KEY: str = ""
    MEILI_ENABLED: bool = True
    #: 单次请求超时（秒）。搜索是锦上添花，不能让它拖慢或拖垮主流程。
    MEILI_TIMEOUT: int = 5
    #: 是否把生活分享也纳入索引（规划书第十二章：默认不索引，可选开关）
    SEARCH_INDEX_SHARES: bool = False

    # ---------- AI（可选） ----------
    AI_ENABLED: bool = False
    AI_API_KEY: str | None = None
    AI_BASE_URL: str | None = None
    AI_MODEL: str | None = None
    #: 单次调用超时（秒）。摘要长文本可能超过 30 秒，按需调大；写死会让
    #: 「解析一句话待办」（几秒）和「摘要一篇长笔记」被迫共用同一个值。
    AI_TIMEOUT: float = 30.0

    # ---------- 邮件通知（可选，SMTP） ----------
    #: 四项 SMTP_* 全部配置且 NOTIFY_EMAIL 非空才启用（见 smtp_ready）。
    #: QQ / 163 邮箱开「SMTP 授权码」即可；465 走隐式 SSL，其余端口 STARTTLS。
    SMTP_HOST: str = ""
    SMTP_PORT: int = 465
    SMTP_USER: str = ""
    SMTP_PASSWORD: str = ""
    #: 发件人显示地址；留空取 SMTP_USER
    SMTP_FROM: str = ""
    #: 通知收件人（单账号站即站长本人邮箱）；留空 = 不启用邮件通知
    NOTIFY_EMAIL: str = ""
    #: 每次答卷提交都发一封。班级规模下容易扰民，默认关；待办摘要由
    #: ``python -m app.cli notify-todo-due`` 每日计划任务触发，无独立开关
    NOTIFY_EXAM_SUBMIT: bool = False

    @property
    def smtp_ready(self) -> bool:
        return bool(self.SMTP_HOST and self.SMTP_USER and self.SMTP_PASSWORD and self.NOTIFY_EMAIL)

    @property
    def smtp_from(self) -> str:
        return self.SMTP_FROM or self.SMTP_USER

    # ---------- IP 归属地（可选，ip2region） ----------
    #: xdb 数据文件路径（相对 backend 运行目录）。文件不存在时 ip_region
    #: 恒为空、上报不受影响；数据不入发布包与版本库，见 docs/dev-guide.md
    IP2REGION_XDB: str = "./data/ip2region_v4.xdb"

    # ---------- 域名证书部署 ----------
    #: 证书落盘根目录（相对 backend 运行目录）；生产通过共享卷挂载给 Nginx
    CERT_DIR: str = "./certs"
    #: 证书落盘后可选执行的重载命令（如 ``nginx -s reload``），留空则仅写盘不执行
    CERT_RELOAD_CMD: str = ""

    # ---------- 上传 ----------
    UPLOAD_DIR: str = "./uploads"
    UPLOAD_MAX_SIZE_MB: int = 12
    IMAGE_MAX_EDGE: int = 1920
    IMAGE_QUALITY: int = 80
    SNAPSHOT_RETAIN_DAYS: int = 30

    # ---------- 站点 ----------
    SITE_DOMAIN: str = Field(..., description="生产 example.com，本地 localhost:5173")
    SITE_URL: str | None = None
    FORCE_HTTPS: bool = False

    # ---------- CORS ----------
    # 留空即「不需要 CORS」：开发环境下由 ``cors_origin_list`` 自动补上本地默认值，
    # 生产环境保持空——各子域都经 OpenResty 同域反代 /api/，本就同源。
    CORS_ORIGINS: str = ""

    # ---------- 校验 ----------
    @model_validator(mode="before")
    @classmethod
    def _drop_blank_env(cls, data: object) -> object:
        """丢弃 ``.env`` 里「留空」的键，让字段回落到各自的默认值。

        ``.env`` 里写 ``API_DOCS_ENABLED=``（等号后什么都不写）是最自然的「留空」
        写法，但 ``python-dotenv`` 会把它读成空字符串 ``""`` 而不是 ``None``。
        不处理会踩两个坑：

        1. **布尔字段直接报错**：``API_DOCS_ENABLED=`` 时 pydantic 会尝试把 ``""``
           解析成 bool，抛 ``bool_parsing``，整个应用起不来（曾导致容器启动失败）。
        2. **可选字符串字段语义错了**：``AI_API_KEY`` 变成 ``""`` 而非 ``None``，
           所有 ``is None`` 判断失准。

        这里直接**把空值键删掉**（而不是折成 ``None``）：删掉后该字段按「未提供」
        处理，落到自己的默认值上。对默认值就是 ``None`` 的可空字段（如
        ``API_DOCS_ENABLED`` / ``AI_API_KEY``），效果与给 ``None`` 完全一致；
        对有实际默认值的字段（如 ``APP_ENV="development"``），则能正确回落而不会
        被 ``None`` 覆盖掉默认值。

        必填字段（``SECRET_KEY`` 等，`Field(...)`）留空后会被当成「缺失」，
        pydantic 报 ``missing``，提示比 ``bool_parsing`` 之类的类型错误准确得多。
        """
        if isinstance(data, dict):
            return {key: value for key, value in data.items() if not _is_blank(value)}
        return data

    @field_validator("DATABASE_URL")
    @classmethod
    def _normalize_database_url(cls, value: str) -> str:
        """允许书写 ``mysql://``，自动补全为异步驱动 ``mysql+asyncmy://``。"""
        if value.startswith("mysql://"):
            return value.replace("mysql://", "mysql+asyncmy://", 1)
        return value

    @field_validator("LOG_LEVEL")
    @classmethod
    def _normalize_log_level(cls, value: str) -> str:
        return value.upper()

    @model_validator(mode="after")
    def _validate_search_and_production_secrets(self) -> Settings:
        """校验搜索密钥及生产环境禁止继续使用仓库 ``.env.dev`` 里的公开示例密钥。"""
        if self.MEILI_ENABLED and not self.MEILI_MASTER_KEY.strip():
            raise ValueError("启用 Meilisearch（MEILI_ENABLED=true）时必须配置 MEILI_MASTER_KEY")

        if not self.is_production:
            return self
        dev_defaults = {
            "SECRET_KEY": "Y7GzZOIHzLd6uFjAC5z5gTflZsMcDhkSBhE0ptnEFk6vK73kid42ioLXLvYWmLvV",
            "FERNET_KEY": "OwWohHO7AW8hfA0TK6RM8Z_SmJuXkTTjaT14RLqUzB4=",
            "MEILI_MASTER_KEY": "fZdpIvYKmVCU-BMwMEXKp7H1uvA-oqS3",
        }
        exposed = [
            name for name, dev_value in dev_defaults.items() if getattr(self, name) == dev_value
        ]
        if exposed:
            raise ValueError(
                f"生产环境禁止使用 .env.dev 默认密钥（{', '.join(exposed)}），请重新生成后再启动"
            )
        return self

    # ---------- 派生属性 ----------
    @property
    def is_production(self) -> bool:
        return self.APP_ENV == "production"

    @property
    def expose_error_detail(self) -> bool:
        """错误响应是否带 ``detail``（字段名与校验原因对攻击者有用，生产默认关）。"""
        if self.EXPOSE_ERROR_DETAIL is not None:
            return self.EXPOSE_ERROR_DETAIL
        return not self.is_production

    @property
    def api_docs_enabled(self) -> bool:
        """是否暴露接口文档。生产默认关：完整的 schema 是一份免费的内部结构说明。"""
        if self.API_DOCS_ENABLED is not None:
            return self.API_DOCS_ENABLED
        return not self.is_production

    @property
    def cors_origin_list(self) -> list[str]:
        """允许的跨源列表。

        空值在**开发环境**回落为 ``DEFAULT_CORS_ORIGINS``（Vite 5173 端口），
        生产环境保持为空——生产不需要 CORS，也**不应该**为了省事把公开子域
        列进来：同站 Cookie 会随请求一起发出，那样等于给每个子域开后台权限。
        """
        raw = self.CORS_ORIGINS
        if not raw.strip() and not self.is_production:
            raw = DEFAULT_CORS_ORIGINS
        return [origin.strip() for origin in raw.split(",") if origin.strip()]

    @property
    def upload_path(self) -> Path:
        """上传根目录的绝对路径。"""
        path = Path(self.UPLOAD_DIR)
        return path if path.is_absolute() else (BACKEND_DIR / path).resolve()

    @property
    def rp_https_origin(self) -> str:
        """只切换后台自身的协议，保留非默认端口，禁止由站点根域推导信任来源。"""
        origin = urlsplit(self.RP_ORIGIN.strip())
        if origin.scheme != "http":
            return self.RP_ORIGIN
        authority = origin.netloc.removesuffix(":80")
        return origin._replace(scheme="https", netloc=authority).geturl().rstrip("/")

    @property
    def cert_path(self) -> Path:
        """证书部署根目录的绝对路径。"""
        path = Path(self.CERT_DIR)
        return path if path.is_absolute() else (BACKEND_DIR / path).resolve()

    @property
    def log_dir(self) -> Path:
        if self.LOG_DIR.strip():
            path = Path(self.LOG_DIR.strip())
            return path if path.is_absolute() else (BACKEND_DIR / path).resolve()
        return BACKEND_DIR / "logs"

    @property
    def log_to_file(self) -> bool:
        """是否落盘。生产默认关：多 worker 共写同一文件会在午夜轮转时丢日志。"""
        if self.LOG_TO_FILE is not None:
            return self.LOG_TO_FILE
        return not self.is_production

    @property
    def site_url(self) -> str:
        """站点根 URL，用于生成考试分享链接等绝对地址。"""
        if self.SITE_URL:
            return self.SITE_URL.rstrip("/")
        scheme = "https" if self.is_production else "http"
        return f"{scheme}://{self.SITE_DOMAIN}".rstrip("/")


@lru_cache(maxsize=1)
def get_settings() -> Settings:
    """读取并缓存配置。"""
    # 必填字段由 pydantic-settings 在运行时从环境变量 / .env 注入，mypy 无法感知
    return Settings()  # type: ignore[call-arg]


settings = get_settings()
