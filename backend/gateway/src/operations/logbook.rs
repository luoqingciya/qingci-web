use super::*;
use axum::{
    body::Body,
    http::header,
    response::{IntoResponse, Response},
};
use regex::Regex;
use rustix::fs::{Mode, OFlags};
use std::{
    fs::{self, File},
    io::{self, Read, Seek, SeekFrom},
    os::unix::fs::MetadataExt,
    path::PathBuf,
};
use tokio::io::AsyncReadExt;
use tokio_util::io::ReaderStream;

mod rotation;
pub(crate) use rotation::rotate_logs;

// 与后台配置的审计保留期一致。即使通知开关关闭也要轮转两类运维记录。
pub(super) async fn purge_expired(s: &AppState, days: i64) -> Result<(), ApiError> {
    for query in [
        "DELETE FROM ops_audit_logs WHERE created_at < UTC_TIMESTAMP()-INTERVAL ? DAY ORDER BY created_at, id LIMIT 2000",
        "DELETE FROM ops_alert_history WHERE created_at < UTC_TIMESTAMP()-INTERVAL ? DAY ORDER BY created_at, id LIMIT 2000",
    ] {
        sqlx::query(sqlx::AssertSqlSafe(query))
            .bind(days)
            .execute(&s.db)
            .await?;
    }
    Ok(())
}

pub(super) fn router() -> Router<Shared> {
    Router::new()
        .route("/ops/audit", get(audits))
        .route("/ops/alerts/history", get(history))
        .route("/ops/logs", get(logs))
        .route("/ops/logs/download", get(download))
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
    let total: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT COUNT(*){filter}")))
        .bind(&a)
        .bind(&a)
        .bind(&b)
        .bind(&b)
        .bind(&c)
        .bind(&c)
        .fetch_one(&s.db)
        .await?;
    let items = sqlx::query(sqlx::AssertSqlSafe(format!(
        "SELECT *{filter} ORDER BY id DESC LIMIT ? OFFSET ?"
    )))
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
pub(super) fn path(name: &str) -> PathBuf {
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
// Older access logs and upstream errors can contain private links in plain text.
static LEGACY_ACCESS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"^(\S+) - .*? (\[[^\]]+\] "[^"]*" \d{3} \d+) ".*$"#).unwrap());
static PRIVATE_PATH: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?i)(/(?:api/(?:v[0-9]+/)?(?:exam/take|platform/(?:pastes|drops)/s)|p|d|go)/|https?://exam\.[^/\s"]+/)[^/\s?#"']+"#).unwrap()
});
static REQUEST_QUERY: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"((?:^|[ \t"]|https?://[^/\s"]+)/[^\s"?]*)\?[^\s"]*"#).unwrap());
fn preview(line: &str) -> String {
    let text = ANSI.replace_all(line, "");
    let text = REQUEST_QUERY.replace_all(&text, "$1");
    let text = PRIVATE_PATH.replace_all(&text, "$1[hidden]");
    let text = HEAD.replace_all(&text, "${1}[hidden]");
    SECRET.replace_all(&text, "${1}[hidden]").into_owned()
}
fn preview_access(line: &str) -> String {
    // The old combined format ended in quoted forwarding headers. The new
    // format ends with numeric timings and an opaque request ID.
    if line.ends_with('"') {
        preview(&LEGACY_ACCESS.replace(line, "$1 - - $2"))
    } else {
        preview(line)
    }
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
pub(super) fn open_log(path: &std::path::Path) -> Option<(File, u64)> {
    let flags = OFlags::RDONLY | OFlags::CLOEXEC | OFlags::NOFOLLOW | OFlags::NONBLOCK;
    let file = File::from(rustix::fs::open(path, flags, Mode::empty()).ok()?);
    let meta = file.metadata().ok()?;
    (meta.is_file() && meta.nlink() == 1).then_some((file, meta.len()))
}

const LOG_BLOCK: usize = 32 * 1024;
const LOG_WINDOW: usize = 2 * 1024 * 1024;

fn read_tail(mut file: impl Read + Seek, len: u64, wanted: usize) -> io::Result<Vec<u8>> {
    let mut end = len;
    let floor = len.saturating_sub(LOG_WINDOW as u64);
    let mut blocks = Vec::new();
    let mut breaks = 0;
    // One extra delimiter covers both an incomplete first line and a trailing LF.
    while end > floor && breaks <= wanted {
        let start = end.saturating_sub(LOG_BLOCK as u64).max(floor);
        file.seek(SeekFrom::Start(start))?;
        let mut block = vec![0; (end - start) as usize];
        file.read_exact(&mut block)?;
        breaks += block.iter().filter(|&&b| b == b'\n').count();
        blocks.push(block);
        end = start;
    }
    blocks.reverse();
    let mut bytes = if blocks.len() == 1 {
        blocks.pop().unwrap()
    } else {
        blocks.concat()
    };
    if end > 0 {
        let skip = bytes
            .iter()
            .position(|&b| b == b'\n')
            .map_or(bytes.len(), |n| n + 1);
        bytes.drain(..skip);
    }
    Ok(bytes)
}

async fn logs(_: AuthUser, Query(q): Query<Filter>) -> Result<Response, ApiError> {
    tokio::task::spawn_blocking(move || log_preview(q))
        .await
        .map_err(|_| fail("读取日志失败"))?
}
fn log_preview(q: Filter) -> Result<Response, ApiError> {
    let (src, name, title) = source(&q)?;
    let mut sources = vec![];
    for (k, f, label) in SOURCES {
        let meta = fs::symlink_metadata(path(f))
            .ok()
            .filter(|m| m.is_file() && m.nlink() == 1);
        sources.push(json!({"key":k,"label":label,"available":meta.is_some(),"size_bytes":meta.map_or(0,|m|m.len())}));
    }
    let cap = q.lines.unwrap_or(200).clamp(10, 1000);
    let keyword = q.keyword.unwrap_or_default().to_lowercase();
    let mut severity = q.level.unwrap_or_default().to_ascii_uppercase();
    if severity == "WARN" {
        severity = "WARNING".into()
    }
    let wanted = if keyword.is_empty() && severity.is_empty() {
        cap
    } else {
        cap * 3
    };
    let (origin, size, bytes) = if let Some((f, len)) = open_log(&path(name)) {
        let bytes = read_tail(f, len, wanted).map_err(|_| fail("读取日志失败"))?;
        ("file", len, bytes)
    } else {
        ("missing", 0, vec![])
    };
    let redact = if src == "nginx_access" {
        preview_access
    } else {
        preview
    };
    let (lines, levels): (Vec<_>, Vec<_>) = String::from_utf8_lossy(&bytes)
        .lines()
        .rev()
        .take(wanted)
        .map(redact)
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
    let mut data = json!({
        "source":src, "label":title, "origin":origin, "path":path(name),
        "file_size_bytes":size, "line_count":lines.len(), "levels":levels, "sources":sources
    });
    data["lines"] = Value::Array(lines.into_iter().map(Value::String).collect());
    Ok(crate::response::private_response(data))
}
async fn download(_: AuthUser, Query(q): Query<Filter>) -> Result<Response, ApiError> {
    let (_, name, _) = source(&q)?;
    let body = match tokio::task::spawn_blocking(move || open_log(&path(name)))
        .await
        .map_err(|_| fail("读取日志失败"))?
    {
        Some((f, n)) => Body::from_stream(ReaderStream::with_capacity(
            tokio::fs::File::from_std(f).take(n),
            LOG_BLOCK,
        )),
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
    fn logs_only_open_regular_single_link_files() {
        let temp = tempfile::tempdir().unwrap();
        let log = temp.path().join("gateway.log");
        let alias = temp.path().join("other.log");
        fs::write(&log, "hello").unwrap();
        assert_eq!(open_log(&log).unwrap().1, 5);
        assert!(open_log(temp.path()).is_none());
        std::os::unix::fs::symlink(&log, &alias).unwrap();
        assert!(open_log(&alias).is_none());
        fs::remove_file(&alias).unwrap();
        fs::hard_link(&log, &alias).unwrap();
        assert!(open_log(&alias).is_none());
    }
    #[test]
    fn tail_reads_only_the_blocks_needed_and_preserves_line_boundaries() {
        let line = format!("{}\n", "a".repeat(99));
        let input = format!("{}final", line.repeat(40_000));
        for (count, blocks) in [(200, 1), (600, 2)] {
            let bytes =
                read_tail(io::Cursor::new(input.as_bytes()), input.len() as u64, count).unwrap();
            assert!(bytes.len() <= blocks * LOG_BLOCK && bytes.len() > blocks * LOG_BLOCK - 101);
            let text = String::from_utf8(bytes).unwrap();
            assert_eq!(
                text.lines().rev().take(count).collect::<Vec<_>>(),
                input.lines().rev().take(count).collect::<Vec<_>>()
            );
            assert!(text.starts_with(&line));
        }
        let huge = format!("{}\nkeep\n", "x".repeat(LOG_WINDOW + 1));
        let tail = read_tail(io::Cursor::new(huge.as_bytes()), huge.len() as u64, 200).unwrap();
        assert_eq!(tail, b"keep\n");
        assert!(read_tail(io::Cursor::new(b""), 0, 10).unwrap().is_empty());
    }

    #[test]
    fn logs_redact() {
        assert_eq!(
            preview_access(
                r#"1.2 - old-user [date] "GET /d/private?x=test HTTP/1.1" 200 12 "https://example.test/private" "UA" "XFF""#
            ),
            r#"1.2 - - [date] "GET /d/[hidden] HTTP/1.1" 200 12"#
        );
        assert_eq!(
            preview(r#"upstream: "https://example.test/api/v1/health?name=private""#),
            r#"upstream: "https://example.test/api/v1/health""#
        );
        let request = preview(
            r#"1.2 [date] "GET /api/v1/exam/take/private-id/check?name=private-name HTTP/1.1" 200 12 "https://exam.example.test/private-id" "#,
        );
        assert!(!request.contains("private"));
        assert!(request.contains("/api/v1/exam/take/[hidden]/check HTTP/1.1"));
        assert_eq!(level("nginx_access", &request), "INFO");
        assert_eq!(
            preview("/api/platform/drops/s/key/download /p/content /go/code"),
            "/api/platform/drops/s/[hidden]/download /p/[hidden] /go/[hidden]"
        );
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
