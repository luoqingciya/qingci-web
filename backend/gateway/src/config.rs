use std::env;
use std::net::SocketAddr;
use std::path::PathBuf;

const DEFAULT_CORS_ORIGINS: &str = "http://localhost:5173,http://127.0.0.1:5173";
const AREA_PREFIXES: &[&str] = &["www.", "blog.", "share.", "admin.", "exam."];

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

impl GatewayConfig {
    pub fn from_env() -> Self {
        let _ = dotenvy::from_filename(".env");
        let _ = dotenvy::from_filename("../.env");

        let app_env = non_empty_env("APP_ENV").unwrap_or_else(|| "development".to_string());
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
        let stripped = AREA_PREFIXES
            .iter()
            .find_map(|p| host.strip_prefix(p))
            .unwrap_or(host);
        format!("{scheme}://{area}.{stripped}")
    }

    pub fn post_url(&self, slug: &str) -> String {
        format!("{}/{slug}", self.blog_base_url())
    }
}
