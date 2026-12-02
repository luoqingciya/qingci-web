"""密码的哈希、强度校验与登录锁定策略。

**本模块全部是纯函数**（除了 bcrypt 调用本身），不碰数据库、不读配置，
因此可以脱离应用直接单测。判定「密码够不够强」的规则集中在这里一处，
改规则只改这个文件。

强度策略（与用户确认过）：**长度优先，不强制字符类型混合**。
NIST SP 800-63B 明确建议不要强制大小写数字符号的组合——那只会促使用户写出
``P@ssw0rd1`` 这类「满足规则但很弱」的密码。取而代之的是长度下限 +
黑名单 + 结构性检查。
"""

from __future__ import annotations

import bcrypt

# 最短长度。12 位对单账号个人站略显苛刻，10 位是长度与体验的折中。
MIN_PASSWORD_LENGTH = 10
MAX_PASSWORD_LENGTH = 128
# bcrypt 只处理前 72 字节，``bcrypt>=5.0`` 对更长的输入直接抛 ``ValueError``。
# 128 个字符按 UTF-8 最坏情况可到 512 字节，因此必须按**字节数**单独兜底：
# 72 字节约等于 24 个汉字或 72 个 ASCII 字符。
MAX_PASSWORD_BYTES = 72

# 常见弱口令。**这是最小集合，不是完整字典**——完整方案要接
# HaveIBeenPwned 的 k-anonymity 接口，本项目未接入（见 docs/dev-guide.md）。
_COMMON_PASSWORDS = frozenset(
    {
        "password",
        "password1",
        "password123",
        "passw0rd",
        "p@ssw0rd",
        "1234567890",
        "12345678901",
        "123456789012",
        "qwertyuiop",
        "qwerty123456",
        "iloveyou",
        "admin123456",
        "administrator",
        "letmein123456",
        "welcome123456",
        "abc123456789",
        "a1234567890",
        "1qaz2wsx3edc",
        "qazwsxedc123",
        "asdfghjkl123",
        "zhangsan123",
        "wang123456789",
        "woaini1314520",
        "5201314520a",
        "adminadmin",
        "changeme123",
        "test1234567890",
        "qingci123456",
    }
)

# 用于识别「整串就是一个键盘/字母表顺序」的密码
_SEQUENCES = (
    "0123456789",
    "abcdefghijklmnopqrstuvwxyz",
    "qwertyuiop",
    "asdfghjkl",
    "zxcvbnm",
)


def _looks_sequential(password: str) -> bool:
    """整串是否为某条序列的连续片段（正序或倒序），如 ``0123456789``。"""
    lowered = password.lower()
    return any(lowered in base or lowered in base[::-1] for base in _SEQUENCES)


def validate_password_strength(password: str, *, username: str) -> str | None:
    """校验密码强度。通过返回 ``None``，否则返回**给用户看的**中文原因。

    返回原因而不是布尔值：前端要能直接显示「为什么不行」，
    否则用户只会反复试到放弃。
    """
    if len(password) < MIN_PASSWORD_LENGTH:
        return f"密码至少需要 {MIN_PASSWORD_LENGTH} 位"
    if len(password) > MAX_PASSWORD_LENGTH:
        return f"密码最长 {MAX_PASSWORD_LENGTH} 位"
    if len(password.encode("utf-8")) > MAX_PASSWORD_BYTES:
        return f"密码过长：UTF-8 编码后不能超过 {MAX_PASSWORD_BYTES} 字节（约 24 个汉字）"
    if password.strip() != password:
        return "密码首尾不能有空白字符"
    if username and password.lower() == username.lower():
        return "密码不能与用户名相同"
    if password.lower() in _COMMON_PASSWORDS:
        return "这是常见弱口令，请换一个"
    if len(set(password)) == 1:
        return "密码不能是同一个字符的重复"
    if _looks_sequential(password):
        return "密码不能是连续的顺序字符"
    return None


def hash_password(password: str) -> str:
    """bcrypt 哈希。与恢复码用同一套算法，不额外引入依赖。

    超过 72 字节的输入会被 bcrypt 拒绝（``ValueError``），因此这里显式断言：
    正常调用链先经 :func:`validate_password_strength` 拦截，不会走到这里；
    真走到了说明校验被绕过，宁可报错也不要静默截断。
    """
    raw = password.encode("utf-8")
    if len(raw) > MAX_PASSWORD_BYTES:
        raise ValueError(f"密码 UTF-8 编码后不能超过 {MAX_PASSWORD_BYTES} 字节")
    return bcrypt.hashpw(raw, bcrypt.gensalt()).decode("utf-8")


def verify_password(password: str, password_hash: str | None) -> bool:
    """校验密码。

    ``password_hash`` 为空（账号未设密码）时返回 ``False``——
    调用方应先判断「有没有设密码」再给出针对性提示，不要靠这里区分。
    """
    if not password_hash:
        return False
    raw = password.encode("utf-8")
    # 超长输入不可能是已存密码的原文（存进去时就被 MAX_PASSWORD_BYTES 拦下），
    # 直接判失败，避免 bcrypt 抛 ValueError 变成 500。
    if len(raw) > MAX_PASSWORD_BYTES:
        return False
    try:
        return bcrypt.checkpw(raw, password_hash.encode("utf-8"))
    except ValueError:
        # 哈希串格式非法（例如列被手工改坏）——当作校验失败，不要抛 500
        return False


# ---------------- 登录失败锁定 ----------------

# 允许的连续失败次数，达到后开始锁定
LOCK_AFTER_FAILURES = 5
# 起始锁定时长与上限
_LOCK_BASE_SECONDS = 30
_LOCK_MAX_SECONDS = 900


def lock_seconds_for(failure_count: int) -> int:
    """连续失败 ``failure_count`` 次后需要锁定的秒数；未达阈值返回 0。

    指数退避：5 次 → 30s，6 次 → 60s，7 次 → 120s……封顶 15 分钟。
    锁定是**自愈**的，不需要人工解锁；成功登录会把计数清零。
    """
    if failure_count < LOCK_AFTER_FAILURES:
        return 0
    exponent = failure_count - LOCK_AFTER_FAILURES
    return min(_LOCK_BASE_SECONDS * (2**exponent), _LOCK_MAX_SECONDS)
