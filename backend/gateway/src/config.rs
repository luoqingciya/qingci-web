use std::env;
use std::net::SocketAddr;
use std::path::PathBuf;

use percent_encoding::{utf8_percent_encode, AsciiSet, NON_ALPHANUMERIC};

const DEFAULT_CORS_ORIGINS: &str = "http://localhost:5173,http://127.0.0.1:5173";
const AREA_PREFIXES: &[&str] = &["www.", "blog.", "share.", "admin.", "exam."];
const SLUG_ENCODE: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'_')
    .remove(b'.')
    .remove(b'~');

#[derive(Debug, Clone)]
pub struct GatewayConfig {
    pub app_name: String,
    pub app_env: String,
    pub site_domain: String,
    pub site_url: String,
    pub expose_error_detail: bool,
    pub database_url: String,
    pub secret_key: String,
    pub bind_addr: SocketAddr,
    pub webssh_max_sessions: usize,
    pub webssh_idle_timeout_secs: u64,
    pub cors_origins: Vec<String>,
    pub upload_dir: PathBuf,
    pub session_expire_days: i64,
    pub session_max_age_days: i64,
    pub setup_requires_token: bool,
    pub cert_dir: PathBuf,
    pub sites_dir: PathBuf,
    pub drops_dir: PathBuf,
    pub cert_reload_cmd: String,
}

/// 将 SQLAlchemy 风格的 `mysql+asyncmy://` 改写为 SQLx 支持的 `mysql://`。
pub fn normalize_database_url(raw: &str) -> String {
    let trimmed = raw.trim();
    if let Some(rest) = trimmed.strip_prefix("mysql+") {
        if let Some(idx) = rest.find("://") {
            return format!("mysql://{}", &rest[idx + 3..]);
        }
    }
    trimmed.to_string()
}

fn non_empty_env(name: &str) -> Option<String> {
    env::var(name)
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

fn parse_bool(raw: &str) -> Option<bool> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "1" | "true" | "yes" | "on" => Some(true),
        "0" | "false" | "no" | "off" => Some(false),
        _ => None,
    }
}

fn session_days(key: &str, default: i64) -> i64 {
    match non_empty_env(key) {
        None => default,
        Some(value) => value
            .parse()
            .ok()
            .filter(|n| (1..=36500).contains(n))
            .unwrap_or_else(|| panic!("{key} must be a positive number of days (up to 36500)")),
    }
}

// 生产环境拒绝仓库曾公开的示例密钥。仅保留摘要，报错中不输出配置值。
fn validate_secrets(
    production: bool,
    secret: &str,
    fernet_key: Option<&str>,
    search: bool,
    search_key: Option<&str>,
) -> Result<(), &'static str> {
    if secret.chars().count() < 16 {
        return Err("SECRET_KEY 至少需要 16 个字符");
    }
    if search && search_key.is_none_or(|k| k.trim().is_empty()) {
        return Err("启用 Meilisearch 时必须配置 MEILI_MASTER_KEY");
    }
    if !production {
        return Ok(());
    }
    let fernet = fernet_key
        .filter(|k| fernet::Fernet::new(k).is_some())
        .ok_or("生产环境必须设置有效的 FERNET_KEY")?;
    if crate::auth::sha256_hex(secret)
        == "583bc25f26b1cd8b0840cc297b920ba589f75d88a266cf45af2b8fedd9bdd7cb"
    {
        return Err("生产环境禁止使用示例 SECRET_KEY");
    }
    if crate::auth::sha256_hex(fernet)
        == "b20d6eaa08c2d7666881dcc4606bb456a4eb9e2b30e4f7528f2450a4018059d9"
    {
        return Err("生产环境禁止使用示例 FERNET_KEY");
    }
    if search_key.is_some_and(|key| {
        crate::auth::sha256_hex(key)
            == "490d35b242e378618fbd8966fa03915a4e12075e474e6923fd248ce216966cc0"
    }) {
        return Err("生产环境禁止使用示例 MEILI_MASTER_KEY");
    }
    Ok(())
}

impl GatewayConfig {
    pub fn from_env() -> Self {
        let _ = dotenvy::from_filename(".env");
        let _ = dotenvy::from_filename("../.env");

        let app_env = non_empty_env("APP_ENV").unwrap_or_else(|| "development".to_string());
        assert!(
            matches!(app_env.as_str(), "development" | "production"),
            "APP_ENV 必须是 development 或 production"
        );
        let is_prod = app_env == "production";
        let app_name = non_empty_env("APP_NAME").unwrap_or_else(|| "清辞".to_string());
        let site_domain =
            non_empty_env("SITE_DOMAIN").unwrap_or_else(|| "localhost:5173".to_string());
        let site_url = non_empty_env("SITE_URL")
            .unwrap_or_else(|| {
                let scheme = if is_prod { "https" } else { "http" };
                format!("{scheme}://{site_domain}")
            })
            .trim_end_matches('/')
            .to_string();

        let expose_error_detail = non_empty_env("EXPOSE_ERROR_DETAIL")
            .and_then(|v| parse_bool(&v))
            .unwrap_or(!is_prod);

        let database_url = normalize_database_url(
            &non_empty_env("DATABASE_URL")
                .expect("DATABASE_URL environment variable is required for qingci-gateway"),
        );
        let secret_key = non_empty_env("SECRET_KEY")
            .expect("SECRET_KEY environment variable is required for qingci-gateway");
        // 首次导入证书的独立进程不连接搜索服务，也不读取其运行时口令。
        let search = non_empty_env("MEILI_ENABLED").and_then(|v| parse_bool(&v)) == Some(true)
            && std::env::args().nth(1).as_deref() != Some("bootstrap-tls");
        validate_secrets(
            is_prod,
            &secret_key,
            non_empty_env("FERNET_KEY").as_deref(),
            search,
            non_empty_env("MEILI_MASTER_KEY").as_deref(),
        )
        .expect("无效的应用配置");
        if is_prod {
            assert!(
                non_empty_env("RP_ID").is_some() && non_empty_env("RP_ORIGIN").is_some(),
                "生产环境必须配置 RP_ID 与 RP_ORIGIN"
            );
        }

        let bind_addr: SocketAddr = non_empty_env("GATEWAY_BIND")
            .or_else(|| non_empty_env("WEBSSH_BIND"))
            .unwrap_or_else(|| "0.0.0.0:8001".to_string())
            .parse()
            .expect("Invalid GATEWAY_BIND / WEBSSH_BIND address");

        let webssh_max_sessions = non_empty_env("WEBSSH_MAX_SESSIONS")
            .and_then(|v| v.parse::<usize>().ok())
            .filter(|&v| v > 0)
            .unwrap_or(5);

        let webssh_idle_timeout_secs = non_empty_env("WEBSSH_IDLE_TIMEOUT_SECS")
            .and_then(|v| v.parse::<u64>().ok())
            .filter(|&v| v >= 60)
            .unwrap_or(1800);

        let raw_cors = non_empty_env("CORS_ORIGINS").unwrap_or_else(|| {
            if is_prod {
                String::new()
            } else {
                DEFAULT_CORS_ORIGINS.to_string()
            }
        });
        let cors_origins = raw_cors
            .split(',')
            .map(|s| s.trim().trim_end_matches('/').to_ascii_lowercase())
            .filter(|s| !s.is_empty())
            .collect();

        let cert_dir = PathBuf::from(non_empty_env("CERT_DIR").unwrap_or_else(|| "./certs".into()));
        let sites_dir =
            PathBuf::from(non_empty_env("SITES_DIR").unwrap_or_else(|| "./sites".into()));
        let drops_dir =
            PathBuf::from(non_empty_env("DROPS_DIR").unwrap_or_else(|| "./drops".into()));
        let cert_reload_cmd = non_empty_env("CERT_RELOAD_CMD").unwrap_or_default();

        Self {
            app_name,
            app_env,
            site_domain,
            site_url,
            expose_error_detail,
            database_url,
            secret_key,
            bind_addr,
            webssh_max_sessions,
            webssh_idle_timeout_secs,
            cors_origins,
            upload_dir: PathBuf::from(
                non_empty_env("UPLOAD_DIR").unwrap_or_else(|| "./uploads".into()),
            ),
            session_expire_days: session_days("SESSION_EXPIRE_DAYS", 7),
            session_max_age_days: session_days("SESSION_MAX_AGE_DAYS", 30),
            setup_requires_token: non_empty_env("SETUP_TOKEN").is_some(),
            cert_dir,
            sites_dir,
            drops_dir,
            cert_reload_cmd,
        }
    }

    pub fn is_production(&self) -> bool {
        self.app_env == "production"
    }

    pub fn blog_base_url(&self) -> String {
        self.area_url("blog")
    }

    pub fn area_url(&self, area: &str) -> String {
        if !self.is_production() {
            return format!("{}/{area}", self.site_url);
        }
        let (scheme, host) = match self.site_url.split_once("://") {
            Some((s, h)) => (s, h),
            None => ("https", self.site_url.as_str()),
        };
        let host = host.to_ascii_lowercase();
        let stripped = AREA_PREFIXES
            .iter()
            .find_map(|p| host.strip_prefix(p))
            .unwrap_or(&host);
        format!("{scheme}://{area}.{stripped}")
    }

    pub fn post_url(&self, slug: &str) -> String {
        // 旧版本允许含 ü 等字符的 slug。数据库保存原文，在拼接路径段时统一编码一次。
        let slug = utf8_percent_encode(slug, SLUG_ENCODE);
        format!("{}/{slug}", self.blog_base_url())
    }
}

#[test]
fn production_rejects_invalid_keys() {
    let secret = "example-test-secret";
    let fernet = "MDEyMzQ1Njc4OWFiY2RlZjAxMjM0NTY3ODlhYmNkZWY=";
    assert!(validate_secrets(true, secret, Some(fernet), false, None).is_ok());
    assert!(validate_secrets(true, "short", Some(fernet), false, None).is_err());
    assert!(validate_secrets(true, secret, Some("invalid"), false, None).is_err());
    assert!(validate_secrets(true, secret, Some(fernet), true, None).is_err());
}
