"""基于 httpx 的异步 WebDAV 客户端（零额外第三方依赖）。

兼容坚果云、Nextcloud / OwnCloud、Alist / OpenList、群晖 / 飞牛 NAS、Nginx/Apache WebDAV。
支持：
- 流式上传（PUT）与流式下载（GET），大归档不占满内存；
- 逐级目录创建（MKCOL）；
- 安全解析 PROPFIND XML（使用 defusedxml 防御 XXE）；
- 连通性检测与远端备份文件枚举。
"""

from __future__ import annotations

import asyncio
from collections.abc import AsyncIterator
from dataclasses import dataclass
from pathlib import Path
from urllib.parse import quote, unquote, urlparse

import defusedxml.ElementTree as DefusedET
import httpx

from app.core.errors import BizError, ErrorCode

STREAM_CHUNK_SIZE = 256 * 1024  # 256 KiB


@dataclass(slots=True)
class RemoteFileInfo:
    """远端 WebDAV 文件元信息。"""

    name: str
    size: int
    last_modified: str | None = None


def _encode_path(path: str) -> str:
    """对 URL 路径逐段百分号编码，保留斜杠。"""
    segments = [quote(seg, safe="-_.~") for seg in path.split("/") if seg]
    return "/" + "/".join(segments) if segments else ""


async def _iter_file(path: Path) -> AsyncIterator[bytes]:
    with path.open("rb") as fh:
        while True:
            chunk = fh.read(STREAM_CHUNK_SIZE)
            if not chunk:
                break
            yield chunk


class WebDavClient:
    """轻量异步 WebDAV 客户端。"""

    def __init__(
        self,
        *,
        base_url: str,
        remote_dir: str = "/qingci-backup",
        username: str = "",
        password: str = "",
        verify_tls: bool = True,
        timeout: float = 120.0,
    ) -> None:
        cleaned_base = base_url.strip().rstrip("/")
        if not (cleaned_base.startswith("http://") or cleaned_base.startswith("https://")):
            raise BizError(ErrorCode.PARAM_INVALID, "WebDAV 地址必须以 http:// 或 https:// 开头")
        self.base_url = cleaned_base
        self.remote_dir = "/" + remote_dir.strip("/") if remote_dir.strip("/") else ""
        self.auth = (username, password) if (username or password) else None
        self.verify_tls = verify_tls
        self.timeout = httpx.Timeout(connect=15.0, read=timeout, write=timeout, pool=15.0)

    def _client(self) -> httpx.AsyncClient:
        return httpx.AsyncClient(
            auth=self.auth,
            verify=self.verify_tls,
            timeout=self.timeout,
            follow_redirects=True,
            headers={"User-Agent": "qingci-web-backup/1.0"},
        )

    def _dir_url(self, sub_dir: str | None = None) -> str:
        rel = self.remote_dir if sub_dir is None else sub_dir
        encoded = _encode_path(rel)
        return f"{self.base_url}{encoded}/"

    def _file_url(self, filename: str) -> str:
        clean_name = filename.strip("/")
        if not clean_name or "/" in clean_name or clean_name in {".", ".."}:
            raise BizError(ErrorCode.PARAM_INVALID, "非法备份文件名")
        prefix = _encode_path(self.remote_dir)
        return f"{self.base_url}{prefix}/{quote(clean_name, safe='-_.~')}"

    async def ensure_dir(self) -> None:
        """逐级确保远端备份目录存在。"""
        if not self.remote_dir:
            return
        segments = [seg for seg in self.remote_dir.split("/") if seg]
        async with self._client() as client:
            current = ""
            for seg in segments:
                current = f"{current}/{seg}"
                url = self._dir_url(current)
                try:
                    resp = await client.request("MKCOL", url)
                except httpx.HTTPError as exc:
                    raise BizError(
                        ErrorCode.INTERNAL_ERROR,
                        f"无法连接 WebDAV 服务：{exc}",
                        http_status=502,
                    ) from exc
                # 201 Created; 405 Method Not Allowed / 301 / 200 表示目录已存在；
                # 部分服务（如坚果云）在已存在时可能返回 409 或 403，稍后用 PROPFIND 校验
                if resp.status_code in {200, 201, 204, 301, 302, 405}:
                    continue
                if resp.status_code in {401, 403}:
                    # 403 可能是目录已存在，先用 PROPFIND 探测一次
                    probe = await client.request("PROPFIND", url, headers={"Depth": "0"})
                    if probe.status_code in {200, 207}:
                        continue
                    raise BizError(
                        ErrorCode.PARAM_INVALID,
                        f"WebDAV 认证或权限不足（HTTP {resp.status_code}）",
                    )
                if resp.status_code == 409:
                    probe = await client.request("PROPFIND", url, headers={"Depth": "0"})
                    if probe.status_code in {200, 207}:
                        continue
                raise BizError(
                    ErrorCode.INTERNAL_ERROR,
                    f"创建 WebDAV 目录 {current} 失败（HTTP {resp.status_code}）",
                    http_status=502,
                )

    async def test_connection(self) -> dict[str, object]:
        """测试 WebDAV 连通性，确保目录可访问并列出已有备份文件数。"""
        await self.ensure_dir()
        files = await self.list_files()
        return {
            "ok": True,
            "target_url": self._dir_url(),
            "remote_backup_files": len(files),
        }

    async def list_files(self) -> list[RemoteFileInfo]:
        """列出远端备份目录下的所有文件。"""
        url = self._dir_url()
        body = (
            '<?xml version="1.0" encoding="utf-8"?>'
            '<d:propfind xmlns:d="DAV:">'
            "<d:prop><d:getcontentlength/><d:getlastmodified/><d:resourcetype/></d:prop>"
            "</d:propfind>"
        )
        async with self._client() as client:
            try:
                resp = await client.request(
                    "PROPFIND",
                    url,
                    headers={"Depth": "1", "Content-Type": "application/xml; charset=utf-8"},
                    content=body.encode("utf-8"),
                )
            except httpx.HTTPError as exc:
                raise BizError(
                    ErrorCode.INTERNAL_ERROR,
                    f"连接 WebDAV 失败：{exc}",
                    http_status=502,
                ) from exc

        if resp.status_code == 404:
            return []
        if resp.status_code in {401, 403}:
            raise BizError(
                ErrorCode.PARAM_INVALID,
                f"WebDAV 认证失败或无权访问（HTTP {resp.status_code}）",
            )
        if resp.status_code not in {200, 207}:
            raise BizError(
                ErrorCode.INTERNAL_ERROR,
                f"WebDAV 列目录失败（HTTP {resp.status_code}）",
                http_status=502,
            )

        return self._parse_propfind(resp.content, url)

    def _parse_propfind(self, xml_bytes: bytes, dir_url: str) -> list[RemoteFileInfo]:
        try:
            root = DefusedET.fromstring(xml_bytes)
        except Exception as exc:
            raise BizError(
                ErrorCode.INTERNAL_ERROR,
                f"解析 WebDAV 目录响应失败：{exc}",
                http_status=502,
            ) from exc

        dir_path = unquote(urlparse(dir_url).path).rstrip("/")
        results: list[RemoteFileInfo] = []

        for resp_el in root.iter():
            if not resp_el.tag.endswith("}response") and resp_el.tag != "response":
                continue

            href_text = ""
            size_val = 0
            last_mod: str | None = None
            is_collection = False

            for child in resp_el.iter():
                local = child.tag.rsplit("}", 1)[-1].lower()
                if local == "href" and child.text and not href_text:
                    href_text = child.text.strip()
                elif local == "collection":
                    is_collection = True
                elif local == "getcontentlength" and child.text:
                    try:
                        size_val = int(child.text.strip())
                    except ValueError:
                        size_val = 0
                elif local == "getlastmodified" and child.text:
                    last_mod = child.text.strip()

            if is_collection or not href_text:
                continue

            item_path = unquote(urlparse(href_text).path).rstrip("/")
            if item_path == dir_path:
                continue
            name = item_path.rsplit("/", 1)[-1]
            if not name:
                continue
            results.append(RemoteFileInfo(name=name, size=size_val, last_modified=last_mod))

        results.sort(key=lambda item: item.name, reverse=True)
        return results

    async def upload_file(self, filename: str, local_path: Path) -> None:
        """流式上传本地文件到 WebDAV 目录。"""
        await self.ensure_dir()
        url = self._file_url(filename)
        size = (await asyncio.to_thread(local_path.stat)).st_size
        async with self._client() as client:
            try:
                resp = await client.put(
                    url,
                    content=_iter_file(local_path),
                    headers={
                        "Content-Type": "application/gzip",
                        "Content-Length": str(size),
                    },
                )
            except httpx.HTTPError as exc:
                raise BizError(
                    ErrorCode.INTERNAL_ERROR,
                    f"上传备份到 WebDAV 失败：{exc}",
                    http_status=502,
                ) from exc

        if resp.status_code not in {200, 201, 204}:
            raise BizError(
                ErrorCode.INTERNAL_ERROR,
                f"WebDAV 上传被拒绝（HTTP {resp.status_code}）",
                http_status=502,
            )

    async def download_file(self, filename: str, dest_path: Path) -> int:
        """流式下载远端备份文件到本地路径，返回字节数。"""
        url = self._file_url(filename)
        total = 0
        async with self._client() as client:
            try:
                async with client.stream("GET", url) as resp:
                    if resp.status_code == 404:
                        raise BizError(
                            ErrorCode.RESOURCE_NOT_FOUND,
                            f"远端备份文件不存在：{filename}",
                        )
                    if resp.status_code in {401, 403}:
                        raise BizError(
                            ErrorCode.PARAM_INVALID,
                            f"WebDAV 认证失败或无权下载（HTTP {resp.status_code}）",
                        )
                    if resp.status_code != 200:
                        raise BizError(
                            ErrorCode.INTERNAL_ERROR,
                            f"从 WebDAV 下载备份失败（HTTP {resp.status_code}）",
                            http_status=502,
                        )
                    with dest_path.open("wb") as fh:
                        async for chunk in resp.aiter_bytes(STREAM_CHUNK_SIZE):
                            fh.write(chunk)
                            total += len(chunk)
            except BizError:
                raise
            except httpx.HTTPError as exc:
                raise BizError(
                    ErrorCode.INTERNAL_ERROR,
                    f"下载 WebDAV 备份失败：{exc}",
                    http_status=502,
                ) from exc
        return total

    async def delete_file(self, filename: str) -> None:
        """删除远端备份文件（404 视为已删除）。"""
        url = self._file_url(filename)
        async with self._client() as client:
            try:
                resp = await client.delete(url)
            except httpx.HTTPError as exc:
                raise BizError(
                    ErrorCode.INTERNAL_ERROR,
                    f"删除 WebDAV 远端文件失败：{exc}",
                    http_status=502,
                ) from exc
        if resp.status_code not in {200, 202, 204, 404}:
            raise BizError(
                ErrorCode.INTERNAL_ERROR,
                f"WebDAV 删除失败（HTTP {resp.status_code}）",
                http_status=502,
            )
