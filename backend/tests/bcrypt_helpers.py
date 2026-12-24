"""仅在 pytest 中降低重复初始化账号、签发恢复码的成本。"""

from __future__ import annotations

from functools import partial
from types import SimpleNamespace

import bcrypt
import pytest

from app.modules.auth import password, service


@pytest.fixture(autouse=True)
def fast_bcrypt(monkeypatch: pytest.MonkeyPatch) -> None:
    """保留随机盐、真实哈希和校验，只替换两个认证模块新建盐的默认成本。"""
    test_bcrypt = SimpleNamespace(
        gensalt=partial(bcrypt.gensalt, rounds=4),
        hashpw=bcrypt.hashpw,
        checkpw=bcrypt.checkpw,
    )
    monkeypatch.setattr(password, "bcrypt", test_bcrypt)
    monkeypatch.setattr(service, "bcrypt", test_bcrypt)
