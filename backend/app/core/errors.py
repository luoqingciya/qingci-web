"""业务错误码与业务异常。

约定（规划书 3.1）：

- 成功 ``code = 0``；
- 业务错误码按模块分段，HTTP 状态码与业务码同时使用；
- service 层抛 :class:`BizError`，由全局异常处理器统一转换为响应体；
  路由层不写 try/except。
"""

from __future__ import annotations

from enum import IntEnum
from typing import Any


class ErrorCode(IntEnum):
    """业务错误码。"""

    OK = 0

    # ---------- 通用 10000–10999 ----------
    PARAM_INVALID = 10001
    RESOURCE_NOT_FOUND = 10002
    METHOD_NOT_ALLOWED = 10003
    RATE_LIMITED = 10004
    INTERNAL_ERROR = 10500

    # ---------- 认证 20000–20999 ----------
    UNAUTHENTICATED = 20000
    PASSKEY_VERIFY_FAILED = 20001
    TOTP_VERIFY_FAILED = 20002
    RECOVERY_CODE_INVALID = 20003
    SETUP_ALREADY_DONE = 20004
    FORBIDDEN = 20005
    SESSION_EXPIRED = 20006
    PASSWORD_INVALID = 20007
    PASSWORD_TOO_WEAK = 20008
    LOGIN_LOCKED = 20009
    PASSWORD_NOT_SET = 20010
    PASSKEY_REQUIRED = 20011
    SESSION_NOT_FOUND = 20012
    CANNOT_REVOKE_CURRENT_SESSION = 20013

    # ---------- 博客 30000–30999 ----------
    POST_NOT_FOUND = 30001
    POST_SLUG_CONFLICT = 30002
    CATEGORY_NOT_FOUND = 30003
    TAG_NOT_FOUND = 30004
    CATEGORY_SLUG_CONFLICT = 30005
    TAG_SLUG_CONFLICT = 30006
    #: 删除分类/标签时仍被文章引用（需前端确认后带 force 重试）
    CATEGORY_IN_USE = 30007
    TAG_IN_USE = 30008
    #: 改名后与另一个分类/标签重名（提示用户改用「合并」）
    CATEGORY_NAME_CONFLICT = 30009
    TAG_NAME_CONFLICT = 30010

    # ---------- 分享 31000–31999 ----------
    SHARE_NOT_FOUND = 31001

    # ---------- 工作台 32000–32999 ----------
    TODO_NOT_FOUND = 32001
    NOTE_NOT_FOUND = 32002
    AI_DISABLED = 32003
    AI_UPSTREAM_ERROR = 32004

    # ---------- 考试 33000–33999 ----------
    EXAM_NOT_FOUND = 33001
    EXAM_PARTICIPANT_NOT_FOUND = 33002
    EXAM_NOT_STARTED = 33003
    EXAM_ALREADY_SUBMITTED = 33004
    EXAM_TOKEN_CONFLICT = 33005
    EXAM_STATE_CONFLICT = 33006
    EXAM_DELETE_NEEDS_CONFIRM = 33007
    EXAM_IMPORT_INVALID = 33008
    PROCTOR_SNAPSHOT_LIMIT = 33009
    PROCTOR_SNAPSHOT_NOT_FOUND = 33010

    # ---------- 搜索 34000–34999 ----------
    SEARCH_UNAVAILABLE = 34001

    # ---------- 域名证书与 DNS 35000–35999 ----------
    DNS_ACCOUNT_NOT_FOUND = 35001
    DNS_ACCOUNT_IN_USE = 35002
    DNS_ACCOUNT_VERIFY_FAILED = 35003
    ACME_ACCOUNT_NOT_FOUND = 35004
    ACME_ACCOUNT_IN_USE = 35005
    CERT_NOT_FOUND = 35006
    CERT_ISSUE_FAILED = 35007
    CERT_INVALID_PEM = 35008
    CERT_DEPLOY_FAILED = 35009
    CERT_BUSY = 35010


DEFAULT_MESSAGES: dict[int, str] = {
    ErrorCode.PARAM_INVALID: "参数校验失败",
    ErrorCode.RESOURCE_NOT_FOUND: "资源不存在",
    ErrorCode.METHOD_NOT_ALLOWED: "请求方法不被允许",
    ErrorCode.RATE_LIMITED: "请求过于频繁",
    ErrorCode.INTERNAL_ERROR: "服务端错误",
    ErrorCode.UNAUTHENTICATED: "未认证",
    ErrorCode.PASSKEY_VERIFY_FAILED: "Passkey 验证失败",
    ErrorCode.TOTP_VERIFY_FAILED: "TOTP 验证失败",
    ErrorCode.RECOVERY_CODE_INVALID: "恢复码无效或已使用",
    ErrorCode.SETUP_ALREADY_DONE: "初始化已完成",
    ErrorCode.FORBIDDEN: "无权限",
    ErrorCode.SESSION_EXPIRED: "会话已过期",
    ErrorCode.SESSION_NOT_FOUND: "该设备已不在登录状态",
    ErrorCode.CANNOT_REVOKE_CURRENT_SESSION: "不能撤销当前设备，请直接退出登录",
    ErrorCode.PASSWORD_INVALID: "账号或密码不正确",
    ErrorCode.PASSWORD_TOO_WEAK: "密码强度不足",
    ErrorCode.LOGIN_LOCKED: "登录尝试过于频繁，请稍后再试",
    ErrorCode.PASSWORD_NOT_SET: "该账号尚未设置密码，请使用 Passkey 登录",
    ErrorCode.PASSKEY_REQUIRED: "至少需要保留一枚 Passkey",
    ErrorCode.POST_NOT_FOUND: "文章不存在",
    ErrorCode.POST_SLUG_CONFLICT: "文章 slug 已存在",
    ErrorCode.CATEGORY_NOT_FOUND: "分类不存在",
    ErrorCode.TAG_NOT_FOUND: "标签不存在",
    ErrorCode.CATEGORY_SLUG_CONFLICT: "分类 slug 已存在",
    ErrorCode.TAG_SLUG_CONFLICT: "标签 slug 已存在",
    ErrorCode.CATEGORY_IN_USE: "该分类下还有文章",
    ErrorCode.TAG_IN_USE: "该标签仍被文章使用",
    ErrorCode.CATEGORY_NAME_CONFLICT: "分类名称已存在",
    ErrorCode.TAG_NAME_CONFLICT: "标签名称已存在",
    ErrorCode.SHARE_NOT_FOUND: "动态不存在",
    ErrorCode.TODO_NOT_FOUND: "待办不存在",
    ErrorCode.NOTE_NOT_FOUND: "笔记不存在",
    ErrorCode.AI_DISABLED: "AI 功能未启用",
    ErrorCode.AI_UPSTREAM_ERROR: "AI 服务调用失败",
    ErrorCode.EXAM_NOT_FOUND: "考试不存在或已结束",
    ErrorCode.EXAM_PARTICIPANT_NOT_FOUND: "考生不在名单",
    ErrorCode.EXAM_NOT_STARTED: "考试尚未开始",
    ErrorCode.EXAM_ALREADY_SUBMITTED: "答卷已提交，不可重复提交",
    ErrorCode.EXAM_TOKEN_CONFLICT: "考试 token 已被占用",
    ErrorCode.EXAM_STATE_CONFLICT: "考试当前状态不允许该操作",
    ErrorCode.EXAM_DELETE_NEEDS_CONFIRM: "该操作需要二次确认",
    ErrorCode.EXAM_IMPORT_INVALID: "导入文件格式不正确",
    ErrorCode.PROCTOR_SNAPSHOT_LIMIT: "抓拍数量已达上限",
    ErrorCode.PROCTOR_SNAPSHOT_NOT_FOUND: "抓拍记录不存在",
    ErrorCode.SEARCH_UNAVAILABLE: "搜索服务暂不可用",
    ErrorCode.DNS_ACCOUNT_NOT_FOUND: "DNS 账户不存在",
    ErrorCode.DNS_ACCOUNT_IN_USE: "该 DNS 账户正被证书引用，请先解除关联或删除对应证书",
    ErrorCode.DNS_ACCOUNT_VERIFY_FAILED: "DNS 账户验证失败",
    ErrorCode.ACME_ACCOUNT_NOT_FOUND: "ACME 账户不存在",
    ErrorCode.ACME_ACCOUNT_IN_USE: "该 ACME 账户正被证书引用，请先解除关联或删除对应证书",
    ErrorCode.CERT_NOT_FOUND: "证书不存在",
    ErrorCode.CERT_ISSUE_FAILED: "证书签发失败",
    ErrorCode.CERT_INVALID_PEM: "证书或私钥 PEM 格式无效",
    ErrorCode.CERT_DEPLOY_FAILED: "证书落盘部署失败",
    ErrorCode.CERT_BUSY: "该证书正在签发或续签中，请稍后再试",
}

# 段位默认 HTTP 状态码之外的显式覆盖
_HTTP_STATUS_OVERRIDES: dict[int, int] = {
    ErrorCode.PARAM_INVALID: 400,
    ErrorCode.RESOURCE_NOT_FOUND: 404,
    ErrorCode.METHOD_NOT_ALLOWED: 405,
    ErrorCode.RATE_LIMITED: 429,
    ErrorCode.INTERNAL_ERROR: 500,
    ErrorCode.UNAUTHENTICATED: 401,
    ErrorCode.SESSION_EXPIRED: 401,
    ErrorCode.SESSION_NOT_FOUND: 404,
    ErrorCode.CANNOT_REVOKE_CURRENT_SESSION: 400,
    ErrorCode.PASSKEY_VERIFY_FAILED: 401,
    ErrorCode.TOTP_VERIFY_FAILED: 401,
    ErrorCode.RECOVERY_CODE_INVALID: 401,
    ErrorCode.PASSWORD_INVALID: 401,
    # 密码不合规是入参问题，不是「凭据错误」——用 400 让前端区分「提示怎么改」
    # 与「账号密码不对」两种完全不同的处置方式。
    ErrorCode.PASSWORD_TOO_WEAK: 400,
    ErrorCode.PASSWORD_NOT_SET: 400,
    ErrorCode.LOGIN_LOCKED: 429,
    ErrorCode.PASSKEY_REQUIRED: 409,
    ErrorCode.FORBIDDEN: 403,
    ErrorCode.SETUP_ALREADY_DONE: 409,
    ErrorCode.POST_SLUG_CONFLICT: 409,
    ErrorCode.CATEGORY_SLUG_CONFLICT: 409,
    ErrorCode.TAG_SLUG_CONFLICT: 409,
    ErrorCode.CATEGORY_IN_USE: 409,
    ErrorCode.TAG_IN_USE: 409,
    ErrorCode.CATEGORY_NAME_CONFLICT: 409,
    ErrorCode.TAG_NAME_CONFLICT: 409,
    ErrorCode.EXAM_TOKEN_CONFLICT: 409,
    ErrorCode.EXAM_STATE_CONFLICT: 409,
    ErrorCode.EXAM_DELETE_NEEDS_CONFIRM: 409,
    ErrorCode.EXAM_ALREADY_SUBMITTED: 409,
    ErrorCode.POST_NOT_FOUND: 404,
    ErrorCode.CATEGORY_NOT_FOUND: 404,
    ErrorCode.TAG_NOT_FOUND: 404,
    ErrorCode.SHARE_NOT_FOUND: 404,
    ErrorCode.TODO_NOT_FOUND: 404,
    ErrorCode.NOTE_NOT_FOUND: 404,
    ErrorCode.EXAM_NOT_FOUND: 404,
    ErrorCode.EXAM_PARTICIPANT_NOT_FOUND: 404,
    ErrorCode.EXAM_NOT_STARTED: 403,
    ErrorCode.EXAM_IMPORT_INVALID: 400,
    ErrorCode.PROCTOR_SNAPSHOT_LIMIT: 429,
    ErrorCode.PROCTOR_SNAPSHOT_NOT_FOUND: 404,
    ErrorCode.AI_DISABLED: 403,
    ErrorCode.AI_UPSTREAM_ERROR: 502,
    ErrorCode.SEARCH_UNAVAILABLE: 503,
    ErrorCode.DNS_ACCOUNT_NOT_FOUND: 404,
    ErrorCode.DNS_ACCOUNT_IN_USE: 409,
    ErrorCode.DNS_ACCOUNT_VERIFY_FAILED: 400,
    ErrorCode.ACME_ACCOUNT_NOT_FOUND: 404,
    ErrorCode.ACME_ACCOUNT_IN_USE: 409,
    ErrorCode.CERT_NOT_FOUND: 404,
    ErrorCode.CERT_ISSUE_FAILED: 502,
    ErrorCode.CERT_INVALID_PEM: 400,
    ErrorCode.CERT_DEPLOY_FAILED: 500,
    ErrorCode.CERT_BUSY: 409,
}


def http_status_for(code: int) -> int:
    """业务错误码 → HTTP 状态码。未显式指定的按段位回退。"""
    if code == ErrorCode.OK:
        return 200
    if code in _HTTP_STATUS_OVERRIDES:
        return _HTTP_STATUS_OVERRIDES[code]
    if 10000 <= code <= 10999:
        return 400
    if 20000 <= code <= 20999:
        return 401
    if 30000 <= code <= 35999:
        return 400
    return 500


def default_message(code: int) -> str:
    """取业务错误码的默认文案。"""
    return DEFAULT_MESSAGES.get(code) or f"业务错误 {code}"


class BizError(Exception):
    """业务异常。

    用法::

        raise BizError(ErrorCode.POST_NOT_FOUND)
        raise BizError(ErrorCode.PARAM_INVALID, "标题不能为空", detail={"field": "title"})
    """

    def __init__(
        self,
        code: ErrorCode | int,
        message: str | None = None,
        detail: Any = None,
        http_status: int | None = None,
    ) -> None:
        self.code = int(code)
        self.message = message or default_message(self.code)
        self.detail = detail
        self.http_status = http_status or http_status_for(self.code)
        super().__init__(f"[{self.code}] {self.message}")
