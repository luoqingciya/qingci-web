"""在 All-in-One 容器内首次导入后台证书，兼容 v1.3.1 镜像。"""

import asyncio
import io
import os
import socket
import ssl
import subprocess
import sys
import tempfile
import time
import zipfile
from http.client import HTTPResponse
from pathlib import Path
from urllib.parse import quote, urlsplit

from cryptography import x509
from cryptography.hazmat.primitives.serialization import Encoding
from sqlalchemy import select

LIMIT = 1024 * 1024


def read_pair():
    raw = sys.stdin.buffer.read(LIMIT + 1)
    if len(raw) > LIMIT:
        sys.exit("证书输入超过 1 MiB")
    if sys.argv[1] == "2":
        return raw.split(b"\0", 1)
    with zipfile.ZipFile(io.BytesIO(raw)) as archive:
        pair = []
        for name in ("fullchain.pem", "privkey.pem"):
            with archive.open(name) as member:
                data = member.read(LIMIT + 1)
                if len(data) > LIMIT:
                    sys.exit("证书文件过大")
                pair.append(data)
        return pair


def validate(host, cert, key):
    if b"PRIVATE KEY" in cert:
        sys.exit("证书链中不能包含私钥")
    with tempfile.TemporaryDirectory() as tmp:
        chain = Path(tmp, "fullchain.pem")
        private = Path(tmp, "privkey.pem")
        chain.write_bytes(cert)
        private.write_bytes(key)
        ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER).load_cert_chain(
            chain, private, password=b""
        )
        subprocess.run(
            [
                "openssl",
                "verify",
                "-purpose",
                "sslserver",
                "-verify_hostname",
                host,
                "-untrusted",
                chain,
                chain,
            ],
            check=True,
            capture_output=True,
        )
    leaf = x509.load_pem_x509_certificate(cert)
    san = leaf.extensions.get_extension_for_class(x509.SubjectAlternativeName).value
    if not san.get_values_for_type(x509.DNSName):
        sys.exit("缺少 DNS SAN")
    return leaf.public_bytes(Encoding.DER)


def probe(host, expected):
    # 等待 Nginx 新 worker 接管连接，同时核对 SNI、证书与初始化页。
    context = ssl.create_default_context()
    for _ in range(10):
        time.sleep(0.3)
        try:
            with (
                socket.create_connection(("127.0.0.1", 443), timeout=2) as sock,
                context.wrap_socket(sock, server_hostname=host) as tls,
            ):
                if tls.getpeercert(binary_form=True) != expected:
                    continue
                tls.sendall(
                    f"GET /setup HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n".encode()
                )
                with HTTPResponse(tls) as response:
                    response.begin()
                    if response.status == 200:
                        return
        except OSError:
            continue
    raise RuntimeError("HTTPS probe failed")


async def install(host, cert, key, expected):
    from app.core.config import settings
    from app.core.database import SessionLocal, engine
    from app.modules.ssl.schemas import CertificateUpload
    from app.modules.ssl.service import SslCertificate, upload_certificate

    target = settings.cert_path / host
    created = False
    try:
        # 将证书服务内部的提交限制在外层事务内，探测成功后才写入数据库。
        async with engine.begin() as conn, SessionLocal(bind=conn) as db:
            exists = await db.scalar(
                select(SslCertificate.id).where(SslCertificate.deploy_subdir == host)
            )
            if exists is not None or target.exists() or target.is_symlink():
                sys.exit("已有后台证书记录或目录，未覆盖。请在后台「证书」页管理。")
            request = CertificateUpload(
                name=host,
                deploy_subdir=host,
                fullchain_pem=cert.decode(),
                privkey_pem=key.decode(),
            )
            target.mkdir(mode=0o700)
            created = True
            await upload_certificate(db, request)
            await asyncio.to_thread(probe, host, expected)
    except Exception:
        if created:
            for name in ("fullchain.pem", "privkey.pem"):
                (target / name).unlink(missing_ok=True)
            target.rmdir()
            await asyncio.to_thread(
                subprocess.run,
                ["sudo", "-n", "/usr/local/bin/qingci-reload-nginx"],
                check=True,
            )
        raise
    finally:
        await engine.dispose()


def main():
    os.umask(0o077)
    host = urlsplit(os.environ["RP_ORIGIN"]).hostname
    if not host or host != "admin." + os.environ["SITE_DOMAIN"].lower():
        sys.exit("请检查 RP_ORIGIN 与 SITE_DOMAIN，首次导入仅支持 admin 子域")
    try:
        cert, key = read_pair()
        expected = validate(host, cert, key)
    except Exception:  # noqa: BLE001 - 不回显解析错误中的 PEM 数据
        sys.exit(
            f"请检查证书链、有效期、{host} 域名和匹配的无口令私钥。ZIP 根目录需包含 fullchain.pem 与 privkey.pem。"
        )
    if not os.getenv("DATABASE_URL"):
        password = quote(os.environ.pop("MYSQL_PASSWORD"), safe="")
        user = os.getenv("MYSQL_USER", "qingci_web")
        db = os.getenv("MYSQL_DATABASE", "qingci_web")
        os.environ["DATABASE_URL"] = (
            f"mysql+asyncmy://{user}:{password}@127.0.0.1:3306/{db}"
        )
    try:
        asyncio.run(install(host, cert, key, expected))
    except Exception as exc:  # noqa: BLE001
        # 校验异常、SQL 参数或请求对象可能包含私钥，禁止输出原始异常。
        sys.exit(
            f"证书部署或 HTTPS 检查失败（{type(exc).__name__}），请检查 Nginx 与数据库状态。"
        )


if __name__ == "__main__":
    main()
