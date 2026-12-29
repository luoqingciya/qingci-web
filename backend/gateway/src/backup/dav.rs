use super::*;
use reqwest::{Client, Method, RequestBuilder, Response, Url};
use std::path::Path;
use tokio::io::AsyncWriteExt;
use tokio_util::io::ReaderStream;
pub struct Dav {
    client: Client,
    user: String,
    pass: String,
    base: Url,
    dir: String,
}
fn net(_: reqwest::Error) -> ApiError {
    bad("WebDAV 请求失败，请检查地址、权限及 TLS 设置")
}
impl Dav {
    pub fn new(c: &Config) -> Result<Self> {
        let base = Url::parse(&c.url).map_err(|_| bad("WebDAV 地址无效"))?;
        if !matches!(base.scheme(), "http" | "https")
            || base.host().is_none()
            || !base.username().is_empty()
            || base.password().is_some()
            || base.query().is_some()
            || base.fragment().is_some()
        {
            return Err(bad("请填写不带凭据和参数的 HTTP(S) 地址"));
        }
        let client = Client::builder()
            .connect_timeout(Duration::from_secs(15))
            .timeout(Duration::from_secs(300))
            .danger_accept_invalid_certs(!c.verify_tls)
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .map_err(net)?;
        let pass = c
            .password_encrypted
            .as_deref()
            .filter(|v| !v.is_empty())
            .map(crate::secrets::decrypt)
            .transpose()?
            .unwrap_or_default();
        Ok(Self {
            client,
            user: c.username.clone(),
            pass,
            base,
            dir: c.remote_dir.clone(),
        })
    }
    fn req(&self, method: Method, url: Url) -> RequestBuilder {
        let r = self.client.request(method, url);
        if self.user.is_empty() && self.pass.is_empty() {
            r
        } else {
            r.basic_auth(&self.user, Some(&self.pass))
        }
    }
    pub async fn ensure(&mut self) -> Result<()> {
        self.select_directory(true).await
    }

    pub async fn open_readonly(&mut self) -> Result<()> {
        self.select_directory(false).await
    }

    async fn select_directory(&mut self, create: bool) -> Result<()> {
        let mut url = self.base.clone();
        for part in self.dir.split('/').filter(|p| !p.is_empty()) {
            if matches!(part, "." | "..") || part.contains('\\') {
                return Err(bad("无效备份目录"));
            }
            url.path_segments_mut()
                .map_err(|_| bad("无效地址"))?
                .pop_if_empty()
                .push(part)
                .push("");
            if !create {
                continue;
            }
            let r = self
                .req(Method::from_bytes(b"MKCOL").unwrap(), url.clone())
                .send()
                .await
                .map_err(net)?;
            if !r.status().is_success() && !matches!(r.status().as_u16(), 405 | 409 | 301) {
                return Err(bad(format!("创建 WebDAV 目录失败（{}）", r.status())));
            }
        }
        self.base = url;
        self.base
            .path_segments_mut()
            .map_err(|_| bad("无效地址"))?
            .pop_if_empty()
            .push("");
        Ok(())
    }
    pub fn target(&self) -> &str {
        self.base.as_str()
    }
    async fn checked(&self, req: RequestBuilder) -> Result<Response> {
        let res = req.send().await.map_err(net)?;
        if !res.status().is_success() {
            return Err(bad(format!("WebDAV 响应异常（{}）", res.status())));
        }
        Ok(res)
    }
    pub async fn list(&self) -> Result<Vec<(String, u64)>> {
        let req=self.req(Method::from_bytes(b"PROPFIND").unwrap(),self.base.clone()).header("Depth","1").header("Content-Type","application/xml").body(r#"<d:propfind xmlns:d="DAV:"><d:prop><d:getcontentlength/><d:resourcetype/></d:prop></d:propfind>"#);
        let mut response = self.checked(req).await?;
        let mut data = vec![];
        while let Some(b) = response.chunk().await.map_err(net)? {
            if data.len() + b.len() > 16 * 1024 * 1024 {
                return Err(bad("远端文件清单过大"));
            }
            data.extend_from_slice(&b)
        }
        Ok(
            qingci_accel::backup::parse_propfind_xml_core(&data, self.target())
                .map_err(io)?
                .into_iter()
                .filter(|r| archive_name(&r.0))
                .map(|r| (r.0, r.1))
                .collect(),
        )
    }
    fn file(&self, name: &str) -> Result<Url> {
        if !archive_name(name) {
            return Err(bad("归档名无效"));
        }
        self.base.join(name).map_err(io)
    }
    pub async fn put(&self, name: &str, path: &Path) -> Result<()> {
        let f = tokio::fs::File::open(path).await.map_err(io)?;
        let req = self
            .req(Method::PUT, self.file(name)?)
            .header("content-length", f.metadata().await.map_err(io)?.len())
            .body(reqwest::Body::wrap_stream(ReaderStream::new(f)));
        self.checked(req).await?;
        Ok(())
    }
    pub async fn get(&self, name: &str, path: &Path, expected: i64) -> Result<()> {
        let mut res = self
            .checked(self.req(Method::GET, self.file(name)?))
            .await?;
        let mut f = tokio::fs::File::create(path).await.map_err(io)?;
        let mut received = 0;
        while let Some(chunk) = res.chunk().await.map_err(net)? {
            received += chunk.len() as i64;
            if expected > 0 && received > expected {
                return Err(bad("远端备份大小与本地记录不一致"));
            }
            f.write_all(&chunk).await.map_err(io)?
        }
        if expected > 0 && received != expected {
            return Err(bad("远端备份大小与本地记录不一致"));
        }
        f.flush().await.map_err(io)
    }
    pub async fn delete(&self, name: &str) -> Result<()> {
        let r = self
            .req(Method::DELETE, self.file(name)?)
            .send()
            .await
            .map_err(net)?;
        if r.status().is_success() || r.status().as_u16() == 404 {
            Ok(())
        } else {
            Err(bad("无法删除远端备份"))
        }
    }
}
fn archive_name(s: &str) -> bool {
    s.len() < 256
        && s.strip_prefix("qingci_")
            .and_then(|p| p.strip_suffix(".tar.gz"))
            .is_some_and(ident)
}
