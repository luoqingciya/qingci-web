//! Gateway publication boundary. Business modules validate their own models;
//! only the selected adapter knows how a rule is serialized or activated.
mod nginx;
use crate::{response::ApiError, AppState};
use std::path::{Path as FilePath, PathBuf};
use tokio::{fs, sync::Mutex};
fn bad(msg: &str) -> ApiError {
    ApiError::param_invalid(msg)
}
fn fail(msg: &str) -> ApiError {
    ApiError::internal(msg)
}
pub(crate) const EDGE: nginx::Nginx = nginx::Nginx;

pub(crate) enum Rule<'a> {
    Redirect {
        host: &'a str,
        path: &'a str,
        target: &'a str,
        status: i32,
    },
    Proxy {
        host: &'a str,
        upstream: &'a str,
        ws: bool,
        limit: i64,
        auth: bool,
    },
    Site {
        slug: &'a str,
        host: &'a str,
        spa: bool,
        listing: bool,
        auth: bool,
        index: &'a str,
        cache: bool,
    },
    Runtime {
        domain: &'a str,
        force: bool,
        block_ip: bool,
        hsts: bool,
        size: i64,
    },
}

pub(crate) trait Driver: Send + Sync {
    fn name(&self) -> &'static str;
    fn runtime_file(&self) -> &'static str;
    fn parse_runtime<'a>(&self, raw: &'a str) -> std::collections::HashMap<&'a str, &'a str>;
    fn tls_snippet(&self, dir: &str, names: &str) -> (String, String, String);
    fn access_log(&self) -> &'static str;
    fn timing(&self, line: &str) -> Option<(u32, Option<u32>)>;
    fn connections(
        &self,
        client: &reqwest::Client,
    ) -> impl std::future::Future<Output = Option<u64>> + Send;
    fn blocklist_file(&self) -> &'static str;
    fn proxies_file(&self) -> &'static str;
    fn sites_file(&self) -> &'static str;
    fn redirects_file(&self) -> &'static str;
    fn certificate(&self, dir: PathBuf, chain: String, key: String) -> Files;
    fn encode(&self, rule: Rule<'_>) -> String;
    fn reload(
        &self,
        command: &str,
    ) -> impl std::future::Future<Output = Result<bool, &'static str>> + Send;
}
pub(crate) struct Publication {
    pub activated: bool,
    pub message: String,
}

async fn reload(s: &AppState, requested: bool) -> Result<Publication, &'static str> {
    if !requested {
        return Ok(Publication {
            activated: false,
            message: "已保存，未请求重载".into(),
        });
    }
    let activated = EDGE.reload(&s.config.cert_reload_cmd).await?;
    let message = if activated {
        format!("{} 配置已校验并热重载", EDGE.name())
    } else {
        "配置已保存，未配置 CERT_RELOAD_CMD，请手动重载".into()
    };
    Ok(Publication { activated, message })
}
pub(crate) static LOCK: Mutex<()> = Mutex::const_new(());

async fn write_atomic(path: &FilePath, data: &[u8], mode: u32) -> Result<(), ApiError> {
    use tokio::io::AsyncWriteExt;
    let parent = path.parent().ok_or_else(|| bad("目录不存在"))?;
    fs::create_dir_all(parent)
        .await
        .map_err(|_| fail("无法创建配置目录"))?;
    if parent.is_symlink() || path.is_symlink() {
        return Err(bad("配置路径禁止使用符号链接"));
    }
    let tmp = parent.join(format!(".pending-{}", crate::crypto::random_code(18)));
    let mut file = fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .mode(mode)
        .open(&tmp)
        .await
        .map_err(|_| fail("无法创建临时配置"))?;
    if file.write_all(data).await.is_err()
        || file.sync_all().await.is_err()
        || fs::rename(&tmp, path).await.is_err()
    {
        let _ = fs::remove_file(&tmp).await;
        return Err(fail("无法写入网关运行配置"));
    }
    Ok(())
}
pub(crate) type Files = Vec<(PathBuf, Vec<u8>, u32)>;
pub(crate) async fn apply(
    s: &AppState,
    tx: sqlx::Transaction<'_, sqlx::MySql>,
    files: Files,
    requested: bool,
) -> Result<String, ApiError> {
    apply_checked(s, tx, files, requested, async { Ok(()) }).await
}
pub(crate) async fn apply_checked(
    s: &AppState,
    tx: sqlx::Transaction<'_, sqlx::MySql>,
    files: Files,
    requested: bool,
    verify: impl std::future::Future<Output = Result<(), ApiError>>,
) -> Result<String, ApiError> {
    publish(s, files, requested, fail, async {
        verify.await?;
        tx.commit().await?;
        Ok(())
    })
    .await
    .map(|p| p.message)
}

pub(crate) async fn publish(
    s: &AppState,
    files: Files,
    requested: bool,
    activation_error: fn(&str) -> ApiError,
    finish: impl std::future::Future<Output = Result<(), ApiError>>,
) -> Result<Publication, ApiError> {
    let mut backup = vec![];

    for (path, _, mode) in &files {
        if path.is_symlink() || path.parent().is_some_and(|p| p.is_symlink()) {
            return Err(bad("配置文件不能为符号链接"));
        }
        let previous = match fs::read(path).await {
            Ok(x) => Some(x),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            Err(_) => return Err(fail("读取原配置失败")),
        };
        backup.push((path.clone(), previous, *mode));
    }
    let result = async {
        for (path, data, mode) in &files {
            write_atomic(path, data, *mode).await?;
        }
        let msg = reload(s, requested).await.map_err(activation_error)?;
        finish.await?;
        Ok(msg)
    }
    .await;
    if result.is_err() {
        for (path, data, mode) in backup {
            if let Some(bytes) = data {
                write_atomic(&path, &bytes, mode).await?
            } else if path.exists() {
                fs::remove_file(&path)
                    .await
                    .map_err(|_| fail("回滚配置失败"))?
            }
        }
        if reload(s, requested).await.is_err() {
            tracing::error!("Gateway failed to reload after restoring previous configuration")
        }
    }
    result
}

pub(crate) fn valid_domain(name: &str) -> bool {
    name.len() <= 253
        && name.split('.').all(|part| {
            !part.is_empty()
                && part.len() <= 63
                && !part.starts_with('-')
                && !part.ends_with('-')
                && part.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
}
