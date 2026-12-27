//! Single-object S3 uploads. Only the file digest and a bounded IO buffer live in memory.
use chrono::Utc;
use hmac::{Hmac, Mac};
use percent_encoding::{utf8_percent_encode, AsciiSet, NON_ALPHANUMERIC};
use reqwest::{
    header::{HeaderValue, AUTHORIZATION, CONTENT_LENGTH, CONTENT_TYPE, ETAG, HOST},
    Body, Client, Method, StatusCode, Url,
};
use sha2::{Digest, Sha256};
use std::{net::IpAddr, path::Path, time::Duration};
use tokio::{
    fs::File,
    io::{AsyncReadExt, AsyncSeekExt},
};
use tokio_util::io::ReaderStream;

pub(super) struct Storage {
    pub endpoint: String,
    pub region: String,
    pub bucket: String,
    pub prefix: String,
    pub access_key: String,
    pub secret_key: String,
    pub path_style: bool,
}

// S3 signs the escaped path verbatim, including '/' between key segments.
const KEY_ENCODE: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'/')
    .remove(b'-')
    .remove(b'.')
    .remove(b'_')
    .remove(b'~');
const IO_BUFFER: usize = 64 * 1024;

fn valid_path(s: &str) -> bool {
    !s.contains('\\')
        && !s.chars().any(char::is_control)
        && s.split('/').all(|part| !matches!(part, "" | "." | ".."))
}

impl Storage {
    pub(super) fn validate(&self) -> Result<(), String> {
        self.url(None).map(|_| ())
    }

    fn url(&self, key: Option<&str>) -> Result<Url, String> {
        let mut url = Url::parse(&self.endpoint).map_err(|_| "对象存储服务地址无效")?;
        let host = url.host_str().ok_or("对象存储服务地址缺少主机名")?;
        if !url.username().is_empty()
            || url.password().is_some()
            || url.path() != "/"
            || url.query().is_some()
            || url.fragment().is_some()
            || self.endpoint.contains(['@', '\\'])
            || self.endpoint.chars().any(char::is_whitespace)
        {
            return Err("请填写不带凭据、路径和参数的对象存储服务地址".into());
        }
        let ip = host.trim_matches(['[', ']']).parse::<IpAddr>().ok();
        let local = cfg!(test) || std::env::var("APP_ENV").as_deref() == Ok("development");
        if url.scheme() != "https"
            && !(url.scheme() == "http" && local && ip.is_some_and(|addr| addr.is_loopback()))
        {
            return Err("对象存储服务地址必须使用 HTTPS".into());
        }
        if !(3..=63).contains(&self.bucket.len())
            || self.bucket.parse::<IpAddr>().is_ok()
            || !self.bucket.split('.').all(|label| {
                !label.is_empty()
                    && !label.starts_with('-')
                    && !label.ends_with('-')
                    && label
                        .bytes()
                        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
            })
        {
            return Err("存储桶名称应为 3 至 63 位小写字母、数字、点或连字符".into());
        }
        if self.region.is_empty()
            || self.region.len() > 64
            || !self
                .region
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        {
            return Err("请填写有效的存储区域".into());
        }
        if self.access_key.is_empty()
            || self.access_key.len() > 256
            || !self
                .access_key
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
            || self.secret_key.trim().is_empty()
            || self.secret_key.len() > 4096
        {
            return Err("请填写有效的对象存储访问密钥和密钥密码".into());
        }
        let prefix = self.prefix.trim_matches('/');
        if prefix.len() > 768 || (!prefix.is_empty() && !valid_path(prefix)) {
            return Err("对象前缀过长或包含无效路径".into());
        }
        let mut path = String::new();
        if self.path_style {
            path.push('/');
            path.push_str(&self.bucket);
        } else {
            if ip.is_some() {
                return Err("使用 IP 地址访问对象存储时，请启用路径风格".into());
            }
            let domain = format!("{}.{host}", self.bucket);
            url.set_host(Some(&domain))
                .map_err(|_| "对象存储域名无效")?;
        }
        if let Some(key) = key {
            if key.len() > 1024
                || !valid_path(key)
                || (!prefix.is_empty() && !key.starts_with(&format!("{prefix}/")))
            {
                return Err("备份对象路径无效或超出指定前缀".into());
            }
            path.push('/');
            path.push_str(&utf8_percent_encode(key, KEY_ENCODE).to_string());
        }
        url.set_path(&path);
        Ok(url)
    }

    // https://docs.aws.amazon.com/AmazonS3/latest/developerguide/sig-v4-header-based-auth.html
    fn authorization(
        &self,
        method: &Method,
        host: &str,
        path: &str,
        timestamp: &str,
        digest: &str,
    ) -> Result<HeaderValue, String> {
        fn mac(key: &[u8], data: &str) -> [u8; 32] {
            let mut h = Hmac::<Sha256>::new_from_slice(key).expect("HMAC accepts any key length");
            h.update(data.as_bytes());
            h.finalize().into_bytes().into()
        }

        let headers = "host;x-amz-content-sha256;x-amz-date";
        let canonical = format!(
            "{method}\n{path}\n\nhost:{host}\nx-amz-content-sha256:{digest}\nx-amz-date:{timestamp}\n\n{headers}\n{digest}"
        );
        let date = &timestamp[..8];
        let scope = format!("{date}/{}/s3/aws4_request", self.region);
        let hash = hex::encode(Sha256::digest(canonical));
        let text = format!("AWS4-HMAC-SHA256\n{timestamp}\n{scope}\n{hash}");
        let key = mac(format!("AWS4{}", self.secret_key).as_bytes(), date);
        let key = mac(&key, &self.region);
        let key = mac(&key, "s3");
        let key = mac(&key, "aws4_request");
        let signature = hex::encode(mac(&key, &text));
        let mut auth = HeaderValue::from_str(&format!(
            "AWS4-HMAC-SHA256 Credential={}/{scope}, SignedHeaders={headers}, Signature={signature}",
            self.access_key
        ))
        .map_err(|_| "对象存储签名无效")?;
        auth.set_sensitive(true);
        Ok(auth)
    }

    async fn send(
        &self,
        url: Url,
        digest: String,
        upload: Option<(File, u64)>,
    ) -> Result<(), String> {
        let put = upload.is_some();
        let method = if put { Method::PUT } else { Method::HEAD };
        let mut host = url.host_str().ok_or("缺少对象存储主机名")?.to_owned();
        if let Some(port) = url.port() {
            host.push_str(&format!(":{port}"));
        }
        let timestamp = Utc::now().format("%Y%m%dT%H%M%SZ").to_string();
        let auth = self.authorization(&method, &host, url.path(), &timestamp, &digest)?;
        let client = Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .no_proxy()
            .connect_timeout(Duration::from_secs(10))
            .timeout(Duration::from_secs(if put { 1800 } else { 20 }))
            .build()
            .map_err(|_| "无法初始化对象存储客户端")?;
        let mut request = client
            .request(method, url)
            .header(HOST, host)
            .header("x-amz-date", timestamp)
            .header("x-amz-content-sha256", digest)
            .header(AUTHORIZATION, auth);
        if let Some((file, size)) = upload {
            request = request
                .header(CONTENT_LENGTH, size)
                .header(CONTENT_TYPE, "application/octet-stream")
                .body(Body::wrap_stream(ReaderStream::with_capacity(
                    file, IO_BUFFER,
                )));
        }
        let response = request.send().await.map_err(|err| {
            if err.is_timeout() {
                "连接对象存储超时，请检查网络或稍后重试"
            } else {
                "对象存储请求失败，请检查服务地址、网络和 TLS 证书"
            }
        })?;
        let status = response.status();
        // Never return remote response bodies. Some services echo credentials and signatures.
        if !status.is_success() {
            let reason = match status {
                s if s.is_redirection() => "服务返回重定向，请填写对应存储区域的直连地址",
                StatusCode::FORBIDDEN if !put => {
                    "请检查密钥、区域及 ListBucket 权限。仅有 PutObject 权限的账号可尝试直接备份"
                }
                StatusCode::FORBIDDEN | StatusCode::UNAUTHORIZED => {
                    "请检查密钥、区域、系统时间和 PutObject 权限"
                }
                StatusCode::NOT_FOUND => "请检查存储桶名称和访问风格",
                StatusCode::PAYLOAD_TOO_LARGE => "文件超过存储服务的单次上传限制",
                _ => "请检查存储服务及配置",
            };
            return Err(format!("对象存储响应 HTTP {}，{reason}", status.as_u16()));
        }
        if put
            && response
                .headers()
                .get(ETAG)
                .is_none_or(|tag| tag.is_empty())
        {
            return Err("上传响应缺少 ETag，无法确认备份已写入".into());
        }
        Ok(())
    }

    pub(super) async fn test(&self) -> Result<(), String> {
        self.send(self.url(None)?, hex::encode(Sha256::digest([])), None)
            .await
    }

    pub(super) async fn put(&self, key: &str, path: &Path) -> Result<(), String> {
        let url = self.url(Some(key))?;
        let failed = |_| "无法读取本地 Git 归档";
        let mut file = File::open(path).await.map_err(failed)?;
        let size = file.metadata().await.map_err(failed)?.len();
        let mut hash = Sha256::new();
        let mut buf = vec![0; IO_BUFFER];
        loop {
            let n = file.read(&mut buf).await.map_err(failed)?;
            if n == 0 {
                break;
            }
            hash.update(&buf[..n]);
        }
        file.rewind().await.map_err(failed)?;
        self.send(url, hex::encode(hash.finalize()), Some((file, size)))
            .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn example() -> Storage {
        Storage {
            endpoint: "https://storage.example.test:9443".into(),
            region: "us-east-1".into(),
            bucket: "backups".into(),
            prefix: "/git/".into(),
            access_key: "TESTACCESS".into(),
            secret_key: "dummy-test-key".into(),
            path_style: true,
        }
    }

    #[test]
    fn signs_the_escaped_path_including_the_nonstandard_port() {
        let s = example();
        let url = s.url(Some("git/team A/main+test.bundle")).unwrap();
        assert_eq!(url.path(), "/backups/git/team%20A/main%2Btest.bundle");
        let auth = s
            .authorization(
                &Method::PUT,
                "storage.example.test:9443",
                url.path(),
                "20250501T120000Z",
                &hex::encode(Sha256::digest("bundle-test")),
            )
            .unwrap();
        // Independently generated with curl --aws-sigv4 aws:amz:us-east-1:s3.
        assert!(auth.is_sensitive());
        assert_eq!(
            auth,
            concat!(
                "AWS4-HMAC-SHA256 Credential=TESTACCESS/20250501/us-east-1/s3/aws4_request, ",
                "SignedHeaders=host;x-amz-content-sha256;x-amz-date, ",
                "Signature=2e509b34943c0fae68f0d620bbb3d6ea10af6260883b2095fd8c6dd5f158e1cc"
            )
        );
    }

    #[test]
    fn validates_endpoint_and_keeps_keys_inside_prefix() {
        let mut s = example();
        s.validate().unwrap();
        for key in [
            "",
            "git/../other",
            "git/./x",
            "git//x",
            "git/a\\b",
            "git2/file",
        ] {
            assert!(s.url(Some(key)).is_err());
        }
        s.path_style = false;
        assert_eq!(
            s.url(Some("git/测 %20?#~")).unwrap().as_str(),
            "https://backups.storage.example.test:9443/git/%E6%B5%8B%20%2520%3F%23~"
        );
        assert_eq!(s.url(None).unwrap().path(), "/");
        s.path_style = true;
        for invalid in [
            "http://example.test",
            "https://name:secret@example.test",
            "https://example.test/bucket",
            "https://example.test/?auth=secret",
            "https://example.test/#secret",
        ] {
            s.endpoint = invalid.into();
            assert!(s.validate().is_err());
        }
    }

    #[tokio::test]
    async fn head_and_streaming_put_require_a_valid_ack_and_do_not_redirect() {
        use axum::{body::Bytes, http::HeaderMap, routing::head, Router};
        let app = Router::new()
            .route("/backups", head(|| async { StatusCode::OK }))
            .route(
                "/backups/git/test.bundle",
                axum::routing::put(|headers: HeaderMap, data: Bytes| async move {
                    assert_eq!(data.len(), IO_BUFFER * 3 + 9);
                    assert_eq!(headers[CONTENT_LENGTH], data.len().to_string());
                    assert_eq!(
                        headers["x-amz-content-sha256"],
                        hex::encode(Sha256::digest(data))
                    );
                    assert!(headers.contains_key(AUTHORIZATION));
                    [(ETAG, "\"object-id\"")]
                }),
            )
            .route(
                "/backups/git/redirect",
                axum::routing::put(|_: Bytes| async {
                    axum::response::Redirect::temporary("/backups/git/test.bundle")
                }),
            )
            .route(
                "/backups/git/no-etag",
                axum::routing::put(|_: Bytes| async { "sensitive response" }),
            );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let mut s = example();
        s.endpoint = format!("http://{}", listener.local_addr().unwrap());
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let tmp = tempfile::NamedTempFile::new().unwrap();
        std::fs::write(tmp.path(), vec![13; IO_BUFFER * 3 + 9]).unwrap();
        s.test().await.unwrap();
        s.put("git/test.bundle", tmp.path()).await.unwrap();
        let redirect = s.put("git/redirect", tmp.path()).await.unwrap_err();
        assert!(redirect.contains("307"), "{redirect}");
        let missing = s.put("git/no-etag", tmp.path()).await.unwrap_err();
        assert!(missing.contains("ETag"));
        assert!(!missing.contains("sensitive"));
        server.abort();
    }
}
