"""密码强度、哈希与锁定策略单测。

全部针对纯函数，不碰数据库、不起应用。
"""

from __future__ import annotations

import pytest

from app.modules.auth.password import (
    LOCK_AFTER_FAILURES,
    MAX_PASSWORD_LENGTH,
    MIN_PASSWORD_LENGTH,
    hash_password,
    lock_seconds_for,
    validate_password_strength,
    verify_password,
)

GOOD = "qingci-web-2026"


# ---------------- 强度校验 ----------------


def test_good_password_passes() -> None:
    assert validate_password_strength(GOOD, username="luoqingci") is None


def test_too_short_is_rejected() -> None:
    reason = validate_password_strength("a" * (MIN_PASSWORD_LENGTH - 1), username="luo")

    assert reason is not None
    assert str(MIN_PASSWORD_LENGTH) in reason


def test_too_long_is_rejected() -> None:
    reason = validate_password_strength("a1" * MAX_PASSWORD_LENGTH, username="luo")

    assert reason is not None
    assert str(MAX_PASSWORD_LENGTH) in reason


def test_password_equal_to_username_is_rejected() -> None:
    """长度够也不能等于用户名——这是最常见的「看似合规」弱密码。"""
    username = "qingciweb2026"

    reason = validate_password_strength(username, username=username)

    assert reason is not None
    assert "用户名" in reason


def test_password_equal_to_username_is_case_insensitive() -> None:
    assert validate_password_strength("QingciWeb2026", username="qingciweb2026") is not None


def test_common_password_is_rejected() -> None:
    reason = validate_password_strength("password123", username="luo")

    assert reason is not None
    assert "弱口令" in reason


def test_common_password_is_rejected_regardless_of_case() -> None:
    assert validate_password_strength("PassWord123", username="luo") is not None


def test_repeated_single_character_is_rejected() -> None:
    reason = validate_password_strength("aaaaaaaaaaaa", username="luo")

    assert reason is not None
    assert "重复" in reason


@pytest.mark.parametrize("password", ["0123456789", "abcdefghijkl", "9876543210"])
def test_sequential_password_is_rejected(password: str) -> None:
    reason = validate_password_strength(password, username="luo")

    assert reason is not None
    assert "顺序" in reason


def test_surrounding_whitespace_is_rejected() -> None:
    """首尾空白几乎总是误粘贴，且会让「看着一样」的密码对不上。"""
    reason = validate_password_strength(f" {GOOD} ", username="luo")

    assert reason is not None
    assert "空白" in reason


def test_long_passphrase_without_symbols_is_accepted() -> None:
    """长度优先：不强制字符类型混合（NIST SP 800-63B）。"""
    assert validate_password_strength("correcthorsebattery", username="luo") is None


# ---------------- 哈希与校验 ----------------


def test_hash_is_salted_and_verifiable() -> None:
    first = hash_password(GOOD)
    second = hash_password(GOOD)

    assert first != second, "bcrypt 每次应产生不同盐值"
    assert verify_password(GOOD, first)
    assert verify_password(GOOD, second)


def test_wrong_password_fails() -> None:
    assert verify_password("qingci-web-2027", hash_password(GOOD)) is False


def test_empty_hash_fails_instead_of_raising() -> None:
    """账号未设密码时返回 False，由调用方给针对性提示，不要抛异常。"""
    assert verify_password(GOOD, None) is False
    assert verify_password(GOOD, "") is False


def test_corrupted_hash_fails_instead_of_raising() -> None:
    """列被手工改坏时不能变成 500。"""
    assert verify_password(GOOD, "not-a-bcrypt-hash") is False


# ---------------- 锁定策略 ----------------


def test_no_lock_before_threshold() -> None:
    for failures in range(LOCK_AFTER_FAILURES):
        assert lock_seconds_for(failures) == 0


def test_lock_grows_exponentially_then_caps() -> None:
    assert lock_seconds_for(LOCK_AFTER_FAILURES) == 30
    assert lock_seconds_for(LOCK_AFTER_FAILURES + 1) == 60
    assert lock_seconds_for(LOCK_AFTER_FAILURES + 2) == 120
    # 封顶 15 分钟，否则长期暴力尝试会把账号永久锁死
    assert lock_seconds_for(LOCK_AFTER_FAILURES + 10) == 900
    assert lock_seconds_for(999) == 900
