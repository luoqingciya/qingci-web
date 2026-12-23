"""域名 SSL 证书、DNS 账户（含华为云 / Webhook / Cloudflare / 阿里云 / DNSPod）与 ACME 账户测试。"""

from __future__ import annotations

import datetime
import json
import stat
from pathlib import Path
from typing import Any

from cryptography import x509
from cryptography.hazmat.primitives import hashes, serialization
from cryptography.hazmat.primitives.asymmetric import ec
from cryptography.x509.oid import NameOID
from fastapi.testclient import TestClient

from app.core import accel
from app.core.config import settings
from tests.auth_helpers import setup_account


def _generate_self_signed_pair(domains: list[str]) -> tuple[str, str]:
    key = ec.generate_private_key(ec.SECP256R1())
    subject = issuer = x509.Name([x509.NameAttribute(NameOID.COMMON_NAME, domains[0])])
    now = datetime.datetime.now(datetime.UTC)
    san = x509.SubjectAlternativeName([x509.DNSName(d) for d in domains])
    cert = (
        x509.CertificateBuilder()
        .subject_name(subject)
        .issuer_name(issuer)
        .public_key(key.public_key())
        .serial_number(x509.random_serial_number())
        .not_valid_before(now - datetime.timedelta(minutes=5))
        .not_valid_after(now + datetime.timedelta(days=90))
        .add_extension(san, critical=False)
        .sign(key, hashes.SHA256())
    )
    cert_pem = cert.public_bytes(serialization.Encoding.PEM).decode("ascii")
    key_pem = key.private_bytes(
        serialization.Encoding.PEM,
        serialization.PrivateFormat.PKCS8,
        serialization.NoEncryption(),
    ).decode("ascii")
    return cert_pem, key_pem


def test_ssl_endpoints_require_auth(client: TestClient) -> None:
    client.cookies.clear()
    assert client.get("/api/ssl/overview").status_code == 401
    assert client.get("/api/ssl/dns-accounts").status_code == 401
    assert client.get("/api/ssl/acme-accounts").status_code == 401
    assert client.get("/api/ssl/certificates").status_code == 401


def test_dns_accounts_all_providers_masking_and_partial_update(
    client: TestClient, monkeypatch: Any
) -> None:
    setup_account(client)

    samples = [
        (
            "华为云主账户",
            "huawei",
            {"access_key": "AKHUAWEI1234", "secret_key": "SKHUAWEI5678", "region": "cn-north-4"},
            "access_key",
            "AKHUAWEI1234",
        ),
        (
            "自定义Hook",
            "webhook",
            {
                "endpoint_url": "https://dns-hook.example.com/acme",
                "auth_header": "X-API-Key",
                "auth_token": "tok_secret_value",
                "hmac_secret": "hmac_secret_value",
            },
            "auth_token",
            "tok_secret_value",
        ),
        (
            "Cloudflare主账户",
            "cloudflare",
            {"api_token": "cf_token_abcdef123456"},
            "api_token",
            "cf_token_abcdef123456",
        ),
        (
            "阿里云DNS",
            "aliyun",
            {"access_key_id": "LTAI_secret_id", "access_key_secret": "ali_secret_key"},
            "access_key_secret",
            "ali_secret_key",
        ),
        (
            "腾讯云DNSPod",
            "dnspod",
            {"secret_id": "AKID_tc_123456", "secret_key": "tc_secret_7890"},
            "secret_key",
            "tc_secret_7890",
        ),
    ]

    created_ids: dict[str, int] = {}
    for name, provider, creds, secret_key, raw_secret in samples:
        resp = client.post(
            "/api/ssl/dns-accounts",
            json={"name": name, "provider": provider, "credentials": creds},
        )
        assert resp.status_code == 200, resp.text
        data = resp.json()["data"]
        assert data["provider"] == provider
        assert secret_key in data["configured_secret_fields"]
        assert raw_secret not in json.dumps(data)
        created_ids[provider] = data["id"]

    # 局部更新时留空密钥应保留原值
    huawei_id = created_ids["huawei"]
    upd = client.put(
        f"/api/ssl/dns-accounts/{huawei_id}",
        json={"credentials": {"access_key": "", "secret_key": "", "region": "ap-southeast-1"}},
    )
    assert upd.status_code == 200
    assert upd.json()["data"]["public_fields"]["region"] == "ap-southeast-1"
    assert "access_key" in upd.json()["data"]["configured_secret_fields"]
    assert "secret_key" in upd.json()["data"]["configured_secret_fields"]

    # Mock Rust 验证调用
    monkeypatch.setattr(
        accel,
        "dns_verify_account_json",
        lambda provider, creds_json: json.dumps({"ok": True, "message": f"verified {provider}"}),
    )
    ver = client.post(f"/api/ssl/dns-accounts/{huawei_id}/verify")
    assert ver.status_code == 200
    assert ver.json()["data"]["ok"] is True

    # 删除无引用的账户成功
    assert client.delete(f"/api/ssl/dns-accounts/{created_ids['dnspod']}").status_code == 200


def test_manual_upload_atomic_deploy_download_and_path_traversal_guard(client: TestClient) -> None:
    setup_account(client)
    cert_pem, key_pem = _generate_self_signed_pair(["example.com", "*.example.com"])

    # 拒绝路径穿越子目录
    bad = client.post(
        "/api/ssl/certificates/upload",
        json={
            "name": "bad-path",
            "fullchain_pem": cert_pem,
            "privkey_pem": key_pem,
            "deploy_subdir": "../escape",
            "auto_deploy": False,
        },
    )
    assert bad.status_code == 400

    # 正常上传并自动落盘
    resp = client.post(
        "/api/ssl/certificates/upload",
        json={
            "name": "主站泛域名",
            "fullchain_pem": cert_pem,
            "privkey_pem": key_pem,
            "deploy_subdir": "main-site",
            "auto_deploy": True,
            "trigger_reload": False,
        },
    )
    assert resp.status_code == 200, resp.text
    cert = resp.json()["data"]
    assert cert["source"] == "manual"
    assert cert["status"] == "active"
    assert "example.com" in cert["domains"]
    assert "*.example.com" in cert["domains"]

    deploy_dir = Path(settings.cert_path) / "main-site"
    fullchain_file = deploy_dir / "fullchain.pem"
    privkey_file = deploy_dir / "privkey.pem"
    assert fullchain_file.exists()
    assert privkey_file.exists()
    assert stat.S_IMODE(privkey_file.stat().st_mode) == 0o600

    # 下载接口
    dl_cert = client.get(f"/api/ssl/certificates/{cert['id']}/download?part=fullchain")
    assert dl_cert.status_code == 200
    assert "BEGIN CERTIFICATE" in dl_cert.text
    dl_key = client.get(f"/api/ssl/certificates/{cert['id']}/download?part=privkey")
    assert dl_key.status_code == 200
    assert "BEGIN PRIVATE KEY" in dl_key.text

    # Nginx 片段接口
    snip = client.get(f"/api/ssl/certificates/{cert['id']}/nginx-snippet")
    assert snip.status_code == 200
    assert (
        "ssl_certificate     /etc/nginx/certs/main-site/fullchain.pem;"
        in snip.json()["data"]["snippet"]
    )


def test_acme_issue_flow_and_in_use_delete_protection(client: TestClient, monkeypatch: Any) -> None:
    setup_account(client)

    dns_resp = client.post(
        "/api/ssl/dns-accounts",
        json={
            "name": "华为云生产",
            "provider": "huawei",
            "credentials": {"access_key": "AK123456", "secret_key": "SK123456"},
        },
    )
    dns_id = dns_resp.json()["data"]["id"]

    acme_resp = client.post(
        "/api/ssl/acme-accounts",
        json={
            "name": "LE 测试",
            "ca_provider": "letsencrypt_staging",
            "email": "ops@example.com",
        },
    )
    assert acme_resp.status_code == 200, acme_resp.text
    acme_id = acme_resp.json()["data"]["id"]
    assert acme_resp.json()["data"]["has_account_key"] is True

    cert_resp = client.post(
        "/api/ssl/certificates",
        json={
            "name": "泛域名测试证书",
            "domains": ["*.demo.example.com", "demo.example.com"],
            "key_type": "ec256",
            "dns_account_id": dns_id,
            "acme_account_id": acme_id,
            "auto_renew": True,
            "renew_before_days": 30,
            "auto_deploy": True,
            "trigger_reload": False,
        },
    )
    assert cert_resp.status_code == 200, cert_resp.text
    cert_id = cert_resp.json()["data"]["id"]

    # 被引用时禁止删除 DNS / ACME 账户
    assert client.delete(f"/api/ssl/dns-accounts/{dns_id}").status_code == 409
    assert client.delete(f"/api/ssl/acme-accounts/{acme_id}").status_code == 409

    # Mock Rust ACME 签发结果
    cert_pem, key_pem = _generate_self_signed_pair(["*.demo.example.com", "demo.example.com"])
    cert_info = json.loads(accel.cert_parse_pem_json(cert_pem))
    monkeypatch.setattr(
        accel,
        "acme_issue_certificate_json",
        lambda req_json: json.dumps(
            {
                "ok": True,
                "fullchain_pem": cert_pem,
                "privkey_pem": key_pem,
                "account_url": "https://acme-staging-v02.api.letsencrypt.org/acme/acct/123",
                "cert_info": cert_info,
                "logs": ["[2026-12-23T02:00:00Z] mock issued ok"],
                "error": None,
            }
        ),
    )

    issued = client.post(f"/api/ssl/certificates/{cert_id}/issue", json={})
    assert issued.status_code == 200, issued.text
    issued_data = issued.json()["data"]
    assert issued_data["status"] == "active"
    assert issued_data["has_certificate"] is True
    assert issued_data["last_deployed_at"] is not None

    # 删除证书后可正常删除 DNS / ACME 账户
    assert client.delete(f"/api/ssl/certificates/{cert_id}").status_code == 200
    assert client.delete(f"/api/ssl/dns-accounts/{dns_id}").status_code == 200
    assert client.delete(f"/api/ssl/acme-accounts/{acme_id}").status_code == 200


def test_manual_certificate_convert_to_acme(client: TestClient, monkeypatch: Any) -> None:
    setup_account(client)
    cert_pem, key_pem = _generate_self_signed_pair(["convert.example.com", "*.convert.example.com"])

    # 1. 上传手动证书（初始 source=manual, auto_renew=False）
    uploaded = client.post(
        "/api/ssl/certificates/upload",
        json={
            "name": "待托管手动证书",
            "fullchain_pem": cert_pem,
            "privkey_pem": key_pem,
            "auto_deploy": False,
        },
    )
    assert uploaded.status_code == 200, uploaded.text
    up_data = uploaded.json()["data"]
    cert_id = up_data["id"]
    orig_not_after = up_data["not_after"]
    assert up_data["source"] == "manual"
    assert up_data["auto_renew"] is False
    assert up_data["has_certificate"] is True

    # 2. 未绑定 DNS/ACME 账户时转为 acme 应返回 400
    bad_conv = client.put(f"/api/ssl/certificates/{cert_id}", json={"source": "acme"})
    assert bad_conv.status_code == 400

    # 3. 创建 DNS 与 ACME 账户并执行转换
    dns_resp = client.post(
        "/api/ssl/dns-accounts",
        json={
            "name": "CF转换测试",
            "provider": "cloudflare",
            "credentials": {"api_token": "cf_convert_token_123"},
        },
    )
    assert dns_resp.status_code == 200
    dns_id = dns_resp.json()["data"]["id"]

    acme_resp = client.post(
        "/api/ssl/acme-accounts",
        json={
            "name": "LE Staging 转换测试",
            "ca_provider": "letsencrypt_staging",
            "email": "admin@convert.example.com",
        },
    )
    assert acme_resp.status_code == 200
    acme_id = acme_resp.json()["data"]["id"]

    converted = client.put(
        f"/api/ssl/certificates/{cert_id}",
        json={
            "source": "acme",
            "dns_account_id": dns_id,
            "acme_account_id": acme_id,
            "renew_before_days": 20,
        },
    )
    assert converted.status_code == 200, converted.text
    conv_data = converted.json()["data"]
    assert conv_data["source"] == "acme"
    assert conv_data["auto_renew"] is True
    assert conv_data["key_type"] == "ec256"
    assert conv_data["renew_before_days"] == 20
    assert conv_data["dns_account_id"] == dns_id
    assert conv_data["acme_account_id"] == acme_id
    assert conv_data["has_certificate"] is True
    assert conv_data["not_after"] == orig_not_after
    assert "转为 ACME" in (conv_data["last_log"] or "")

    # 4. 转换后应可正常发起 ACME 签发/续签
    cert_info = json.loads(accel.cert_validate_pair_json(cert_pem, key_pem))
    monkeypatch.setattr(
        accel,
        "acme_issue_certificate_json",
        lambda req_json: json.dumps(
            {
                "ok": True,
                "fullchain_pem": cert_pem,
                "privkey_pem": key_pem,
                "account_url": "https://acme-staging-v02.api.letsencrypt.org/acme/acct/456",
                "cert_info": cert_info,
                "logs": ["[2026-12-23T08:30:00Z] mock renewed after convert"],
                "error": None,
            }
        ),
    )

    issued = client.post(f"/api/ssl/certificates/{cert_id}/issue", json={})
    assert issued.status_code == 200, issued.text
    assert issued.json()["data"]["status"] == "active"
    assert issued.json()["data"]["source"] == "acme"
