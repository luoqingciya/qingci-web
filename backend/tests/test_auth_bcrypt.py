"""独立验证生产密码和恢复码使用的 bcrypt 参数。"""

from __future__ import annotations

import bcrypt
import pytest

from app.modules.auth import password, service


@pytest.fixture(autouse=True)
def fast_bcrypt() -> None:
    """在本模块覆盖公共加速夹具，直接运行未替换的认证代码。"""


def test_password_and_recovery_code_use_production_bcrypt_cost() -> None:
    default_cost = int(bcrypt.gensalt().split(b"$")[2])
    assert default_cost >= 12

    password_hash = password.hash_password("Example-login-2026")
    (recovery_hash,) = service._hash_recovery_codes(["ABCDEFGH"])
    for stored in (password_hash, recovery_hash):
        assert int(stored.split("$")[2]) == default_cost
    assert password.verify_password("Example-login-2026", password_hash)
    assert service._match_recovered_code("ABCDEFGH", [(1, recovery_hash)]) == 1
