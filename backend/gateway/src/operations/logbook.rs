use super::*;
use axum::{
    body::Body,
    http::header,
    response::{IntoResponse, Response},
};
use regex::Regex;
use std::path::PathBuf;
use tokio::{
    fs,
    io::{AsyncReadExt, AsyncSeekExt},
};
use tokio_util::io::ReaderStream;

pub(super) fn router() -> Router<Shared> {
    Router::new()
        .route("/api/ops/audit", get(audits))
        .route("/api/ops/alerts/history", get(history))
        .route("/api/ops/logs", get(logs))
        .route("/api/ops/logs/download", get(download))
}
pub async fn audit(
    state: &AppState,
    module: &str,
    action: &str,
    actor: &str,
    ip: &str,
    target: &str,
    detail: &str,
) {
    if let Err(err)=sqlx::query("INSERT INTO ops_audit_logs(module,action,level,actor,ip_address,target,detail,created_at) VALUES (?,?,'info',?,?,?,?,UTC_TIMESTAMP())")
 .bind(module).bind(action).bind(actor.chars().take(64).collect::<String>()).bind(ip).bind(target.chars().take(255).collect::<String>()).bind(detail.chars().take(4000).collect::<String>()).execute(&state.db).await{tracing::error!("audit write failed: {err}")}
}
#[derive(Deserialize)]
struct Page {
    keyword: Option<String>,
    level: Option<String>,
    module: Option<String>,
    page: Option<i64>,
    page_size: Option<i64>,
}
async fn audits(_: AuthUser, State(s): State<Shared>, Query(q): Query<Page>) -> ResultJson {
    let page = q.page.unwrap_or(1).clamp(1, 10_000_000);
    let size = q.page_size.unwrap_or(30).clamp(1, 100);
    let filter=" FROM ops_audit_logs WHERE (?='' OR level=?) AND (?='' OR module=?) AND (?='' OR LOCATE(?,CONCAT_WS(' ',module,action,level,actor,ip_address,target,detail))>0)";
    let a = q.level.unwrap_or_default();
    let b = q.module.unwrap_or_default();
    let c = q.keyword.unwrap_or_default();
    let total: i64 = sqlx::query_scalar(&format!("SELECT COUNT(*){filter}"))
        .bind(&a)
        .bind(&a)
        .bind(&b)
        .bind(&b)
        .bind(&c)
        .bind(&c)
        .fetch_one(&s.db)
        .await?;
    let items = sqlx::query(&format!(
        "SELECT *{filter} ORDER BY id DESC LIMIT ? OFFSET ?"
    ))
    .bind(&a)
    .bind(&a)
    .bind(&b)
    .bind(&b)
    .bind(&c)
    .bind(&c)
    .bind(size)
    .bind((page - 1) * size)
    .fetch_all(&s.db)
    .await?
    .iter()
    .map(row_json)
    .collect::<Result<Vec<_>, _>>()?;
    Ok(ok(
        json!({"items":items,"total":total,"page":page,"page_size":size}),
    ))
}
async fn history(_: AuthUser, State(s): State<Shared>, Query(q): Query<Page>) -> ResultJson {
    let page = q.page.unwrap_or(1).clamp(1, 10_000_000);
    let size = q.page_size.unwrap_or(20).clamp(1, 100);
    let total: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM ops_alert_history")
        .fetch_one(&s.db)
        .await?;
    let items = sqlx::query("SELECT * FROM ops_alert_history ORDER BY id DESC LIMIT ? OFFSET ?")
        .bind(size)
        .bind((page - 1) * size)
        .fetch_all(&s.db)
        .await?
        .iter()
        .map(row_json)
        .collect::<Result<Vec<_>, _>>()?;
    Ok(ok(
        json!({"items":items,"total":total,"page":page,"page_size":size}),
    ))
}
const SOURCES: [(&str, &str, &str); 4] = [
    ("app", "app.log", "应用日志"),
    ("gateway", "gateway.log", "Rust 网关日志"),
    ("nginx_error", "nginx-error.log", "Nginx 错误日志"),
    ("nginx_access", "nginx-access.log", "Nginx 访问日志"),
];
#[derive(Deserialize)]
struct Filter {
    source: Option<String>,
    lines: Option<usize>,
    level: Option<String>,
    keyword: Option<String>,
}
fn path(name: &str) -> PathBuf {
    let root = env("LOG_DIR");
    PathBuf::from(if root.is_empty() { "logs" } else { &root }).join(name)
}
fn source(q: &Filter) -> Result<(&'static str, &'static str, &'static str), ApiError> {
    SOURCES
        .into_iter()
        .find(|s| s.0 == q.source.as_deref().unwrap_or("app"))
        .ok_or_else(|| bad("无效的日志来源"))
}
static ANSI: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\x1b\[[0-9;]*m").unwrap());
static SECRET: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?i)(\b(?:[a-z_]*token|password|passwd|ticket|secret|api[_-]?key|otp|code|signature)["']?\s*[:=]\s*)(?:"[^"]*"|'[^']*'|[^\s&"'#;,]+)"#).unwrap()
});
static HEAD: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?i)(\b(?:authorization|cookie|set-cookie)["']?\s*[:=]\s*).*"#).unwrap()
});
static SEVERITY: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)(?:^|\|\s*|\[|\dZ?\s+)(ERROR|CRIT(?:ICAL)?|EMERG|ALERT|FATAL|WARN(?:ING)?|INFO|DEBUG|TRACE|NOTICE|SUCCESS)\b").unwrap()
});
static ACCESS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"\] "[^"]*" (\d{3}) "#).unwrap());
fn preview(line: &str) -> String {
    let text = ANSI.replace_all(line, "");
    let text = HEAD.replace_all(&text, "${1}[hidden]");
    SECRET.replace_all(&text, "${1}[hidden]").into_owned()
}
fn level(src: &str, line: &str) -> &'static str {
    if src == "nginx_access" {
        return ACCESS
            .captures(line)
            .map_or("OTHER", |x| match x[1].as_bytes()[0] {
                b'4' => "WARNING",
                b'5' => "ERROR",
                _ => "INFO",
            });
    }
    let first = line.chars().take(160).collect::<String>();
    SEVERITY
        .captures(&first)
        .map_or("OTHER", |x| match x[1].to_ascii_uppercase().as_str() {
            "WARN" | "WARNING" => "WARNING",
            "INFO" | "SUCCESS" | "NOTICE" => "INFO",
            "DEBUG" | "TRACE" => "DEBUG",
            _ => "ERROR",
        })
}
async fn open(name: &str) -> Option<(fs::File, u64)> {
    let p = path(name);
    if !fs::symlink_metadata(&p).await.ok()?.is_file() {
        return None;
    }
    let f = fs::File::open(p).await.ok()?;
    let size = f.metadata().await.ok()?.len();
    Some((f, size))
}
async fn logs(_: AuthUser, Query(q): Query<Filter>) -> ResultJson {
    let (src, name, title) = source(&q)?;
    let mut sources = vec![];
    for (k, f, label) in SOURCES {
        let meta = fs::symlink_metadata(path(f))
            .await
            .ok()
            .filter(|m| m.is_file());
        sources.push(json!({"key":k,"label":label,"available":meta.is_some(),"size_bytes":meta.map_or(0,|m|m.len())}));
    }
    let mut bytes = vec![];
    let (origin, size) = if let Some((mut f, len)) = open(name).await {
        let start = len.saturating_sub(2 * 1024 * 1024);
        f.seek(std::io::SeekFrom::Start(start))
            .await
            .map_err(|_| fail("日志定位失败"))?;
        f.take(len - start)
            .read_to_end(&mut bytes)
            .await
            .map_err(|_| fail("读取日志失败"))?;
        if start > 0 {
            let n = bytes
                .iter()
                .position(|b| *b == b'\n')
                .map_or(bytes.len(), |n| n + 1);
            bytes.drain(..n);
        }
        ("file", len)
    } else {
        ("missing", 0)
    };
    let cap = q.lines.unwrap_or(200).clamp(10, 1000);
    let keyword = q.keyword.unwrap_or_default().to_lowercase();
    let mut severity = q.level.unwrap_or_default().to_ascii_uppercase();
    if severity == "WARN" {
        severity = "WARNING".into()
    }
    let (lines, levels): (Vec<_>, Vec<_>) = String::from_utf8_lossy(&bytes)
        .lines()
        .rev()
        .take(cap * 3)
        .map(preview)
        .map(|line| {
            let l = level(src, &line);
            (line, l)
        })
        .filter(|(line, l)| {
            (severity.is_empty() || severity == *l)
                && (keyword.is_empty() || line.to_lowercase().contains(&keyword))
        })
        .take(cap)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .unzip();
    Ok(ok(
        json!({"source":src,"label":title,"origin":origin,"path":path(name),"file_size_bytes":size,"line_count":lines.len(),"lines":lines,"levels":levels,"sources":sources}),
    ))
}
async fn download(_: AuthUser, Query(q): Query<Filter>) -> Result<Response, ApiError> {
    let (_, name, _) = source(&q)?;
    let body = match open(name).await {
        Some((f, n)) => Body::from_stream(ReaderStream::new(f.take(n))),
        None => Body::empty(),
    };
    Ok((
        [
            (
                header::CONTENT_DISPOSITION,
                format!("attachment; filename=\"{name}\""),
            ),
            (header::CONTENT_TYPE, "text/plain; charset=utf-8".into()),
            (header::CACHE_CONTROL, "no-store".into()),
        ],
        body,
    )
        .into_response())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn logs_redact() {
        assert_eq!(
            preview("token=x&code=hi Authorization: Bearer a"),
            "token=[hidden]&code=[hidden] Authorization: [hidden]"
        );
        assert_eq!(
            preview(r#"{"password":"foo bar"}"#),
            r#"{"password":[hidden]}"#
        );
        assert_eq!(
            level("nginx_access", r#"1.2 [date] "GET /404" 403 1"#),
            "WARNING"
        );
        assert_eq!(
            level("gateway", "2026-03-12T07:01:20Z ERROR failure"),
            "ERROR"
        );
    }
}
