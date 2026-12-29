//! 精确路径优先，整域规则以 /* 表示。匹配语义与 reload-nginx.sh 保持一致。
use std::collections::{HashMap, HashSet};
use std::io::ErrorKind;
use std::path::Path as FsPath;
use std::sync::Arc;

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::routing::{get, put};
use axum::{Json, Router};
use chrono::{NaiveDateTime, Utc};
use percent_encoding::percent_decode_str;
use reqwest::Url;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sqlx::FromRow;
use tokio::fs;
use tokio::io::AsyncWriteExt;
use tokio::sync::Mutex;

use super::{reload_nginx, NOT_RELOADED, RELOADED};
use crate::auth::AuthUser;
use crate::response::{ok, to_iso8601, ApiError};
use crate::AppState;

pub(super) fn router() -> Router<Arc<AppState>> {
    Router::new()
        .route("/platform/redirects", get(list).post(create))
        .route("/platform/redirects/{id}", put(update).delete(delete))
}

fn default_true() -> bool {
    true
}
fn default_code() -> i32 {
    302
}

#[derive(Deserialize, Serialize, FromRow)]
struct Rule {
    name: String,
    #[serde(default)]
    domain: String,
    source_path: String,
    target_url: String,
    #[serde(default = "default_code")]
    status_code: i32,
    #[serde(default = "default_true")]
    enabled: bool,
    #[serde(default)]
    remark: String,
}

#[derive(Deserialize, Default, PartialEq)]
struct Patch {
    name: Option<String>,
    domain: Option<String>,
    source_path: Option<String>,
    target_url: Option<String>,
    status_code: Option<i32>,
    enabled: Option<bool>,
    remark: Option<String>,
}

#[derive(FromRow)]
struct Row {
    id: i64,
    #[sqlx(flatten)]
    rule: Rule,
    hits: i64,
    created_at: NaiveDateTime,
    updated_at: NaiveDateTime,
}

impl Row {
    fn json(&self) -> Value {
        let mut value = json!(self.rule);
        value["id"] = json!(self.id);
        value["hits"] = json!(self.hits);
        value["created_at"] = json!(to_iso8601(self.created_at));
        value["updated_at"] = json!(to_iso8601(self.updated_at));
        value
    }
}

fn valid_domain(domain: &str) -> bool {
    domain.len() <= 253
        && domain.split('.').all(|part| {
            !part.is_empty()
                && part.len() <= 63
                && !part.starts_with('-')
                && !part.ends_with('-')
                && part.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
}

fn protected(path: &str) -> bool {
    let first = path.split('/').nth(1).unwrap_or_default();
    ["api", "_qingci_auth", "nginx-health", ".well-known"]
        .iter()
        .any(|part| first.eq_ignore_ascii_case(part))
}

fn admin_host(domain: &str) -> String {
    let host = domain
        .split(':')
        .next()
        .unwrap_or_default()
        .trim_end_matches('.')
        .to_ascii_lowercase();
    let base = ["admin.", "www.", "blog.", "share.", "exam."]
        .iter()
        .find_map(|prefix| host.strip_prefix(prefix))
        .unwrap_or(&host);
    format!("admin.{base}")
}

// 后台可热更新站点主域名，容器环境变量在重启之前不会同步改变。
async fn admin_hosts(state: &AppState) -> Result<Vec<String>, ApiError> {
    let mut hosts = vec![admin_host(&state.config.site_domain)];
    match fs::read_to_string(state.config.cert_dir.join(".runtime.env")).await {
        Ok(data) => hosts.extend(
            data.lines()
                .filter_map(|line| line.strip_prefix("SITE_DOMAIN="))
                .map(admin_host),
        ),
        Err(e) if e.kind() == ErrorKind::NotFound => {}
        Err(e) => return Err(internal(e)),
    }
    Ok(hosts)
}

fn safe_field(value: &str) -> bool {
    !value
        .chars()
        .any(|c| c.is_whitespace() || c.is_control() || ";\"'{}|\\`$<>".contains(c))
}

fn valid_source(path: &str) -> bool {
    path == "/*"
        || (path.starts_with('/')
            && path.len() <= 255
            && !path.contains("//")
            && !path.contains(['?', '#', '%', '*'])
            && !path.split('/').any(|p| matches!(p, "." | ".."))
            && safe_field(path)
            && !protected(path))
}

type Route = (String, String);

/// Nginx 使用 $host 和已解码的 $uri 匹配，端口、协议、查询和片段不参与判环。
fn target(value: &str, domain: &str) -> Result<(String, Route), ApiError> {
    let invalid =
        || ApiError::param_invalid("目标必须是有效的 HTTP(S) 地址或以单个 / 开头的站内路径");
    if !safe_field(value)
        || value.starts_with("//")
        || value.len() > 1000
        || value
            .split('%')
            .skip(1)
            .any(|s| s.len() < 2 || !s.as_bytes()[..2].iter().all(u8::is_ascii_hexdigit))
    {
        return Err(invalid());
    }

    let local = value.starts_with('/');
    let base = "https://redirect.invalid";
    let url = if local {
        Url::parse(&format!("{base}{value}"))
    } else {
        let (scheme, rest) = value.split_once("://").ok_or_else(invalid)?;
        let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
        if !matches!(scheme.to_ascii_lowercase().as_str(), "http" | "https")
            || host.is_empty()
            || host.ends_with(':')
            || host.contains('@')
        {
            return Err(invalid());
        }
        Url::parse(value)
    }
    .map_err(|_| invalid())?;
    let host = if local {
        domain
    } else {
        let name = url.host_str().ok_or_else(invalid)?.trim_end_matches('.');
        if !valid_domain(name)
            && name
                .trim_matches(['[', ']'])
                .parse::<std::net::Ipv6Addr>()
                .is_err()
        {
            return Err(invalid());
        }
        name
    };
    let normalized = url
        .as_str()
        .strip_prefix(if local { base } else { "" })
        .ok_or_else(invalid)?;
    if normalized.starts_with("//") || normalized.len() > 1000 || !safe_field(normalized) {
        return Err(invalid());
    }
    let decoded = percent_decode_str(url.path())
        .decode_utf8()
        .map_err(|_| invalid())?;
    if decoded.chars().any(char::is_control) {
        return Err(invalid());
    }
    let mut path = decoded.to_string();
    while path.contains("//") {
        path = path.replace("//", "/");
    }
    if path.split('/').any(|part| matches!(part, "." | "..")) {
        return Err(invalid());
    }
    Ok((normalized.to_owned(), (host.to_owned(), path)))
}

impl Rule {
    fn validate(&mut self, admins: &[String]) -> Result<Route, ApiError> {
        self.name = self.name.trim().to_owned();
        self.remark = self.remark.trim().to_owned();
        self.domain = self.domain.trim().to_ascii_lowercase();
        self.source_path = self.source_path.trim().to_owned();
        if self.name.is_empty()
            || self.name.chars().count() > 80
            || self.remark.chars().count() > 255
        {
            return Err(ApiError::param_invalid(
                "规则名称须为 1 至 80 个字符，备注最多 255 个字符",
            ));
        }
        if !valid_domain(&self.domain) {
            return Err(ApiError::param_invalid(
                "请输入有效域名，不含协议、端口或路径",
            ));
        }
        if !valid_source(&self.source_path) {
            return Err(ApiError::param_invalid(
                "请输入有效的精确路径，不能包含查询、片段、编码或系统保留路径",
            ));
        }
        if admins.contains(&self.domain)
            && matches!(
                self.source_path
                    .trim_end_matches('/')
                    .to_ascii_lowercase()
                    .as_str(),
                "" | "/*" | "/login" | "/certs" | "/setup" | "/dashboard"
            )
        {
            return Err(ApiError::param_invalid(
                "为保留后台登录和管理入口，管理域名不能设置整域或管理入口重定向",
            ));
        }
        if !matches!(self.status_code, 301 | 302) {
            return Err(ApiError::param_invalid("重定向状态码仅支持 301 或 302"));
        }
        let (normalized, dest) = target(self.target_url.trim(), &self.domain)?;
        if self.domain == dest.0 && (self.source_path == "/*" || self.source_path == dest.1) {
            return Err(ApiError::param_invalid(
                "不能重定向到自身，整域名跳转须指向其他域名",
            ));
        }
        self.target_url = normalized;
        Ok(dest)
    }
}

/// 同一来源可保存多个停用草稿，启用时须保证匹配唯一、整条跳转链无环。
fn render(rows: &mut [Row], admins: &[String]) -> Result<String, ApiError> {
    let mut links = HashMap::new();
    let mut content = String::new();
    for row in rows.iter_mut().filter(|row| row.rule.enabled) {
        let rule = &mut row.rule;
        let dest = rule.validate(admins)?;
        let key = (rule.domain.clone(), rule.source_path.clone());
        if links.insert(key, dest).is_some() {
            return Err(ApiError::conflict(
                "同域名下该来源已有启用的规则，请先停用原规则",
            ));
        }
        content.push_str(&format!(
            "{}|{}|{}|{}\n",
            rule.domain, rule.source_path, rule.target_url, rule.status_code
        ));
    }
    let mut checked = HashSet::new();
    for start in links.keys() {
        let mut chain = HashSet::new();
        let mut current = start;
        while !checked.contains(current) {
            if !chain.insert(current) {
                return Err(ApiError::conflict("启用后会产生循环重定向，请检查目标地址"));
            }
            let dest = &links[current];
            if protected(&dest.1) {
                break;
            }
            let Some((next, _)) = links
                .get_key_value(dest)
                .or_else(|| links.get_key_value(&(dest.0.clone(), "/*".to_owned())))
            else {
                break;
            };
            current = next;
        }
        checked.extend(chain);
    }
    Ok(content)
}

const SELECT: &str = "SELECT id, name, domain, source_path, target_url, status_code, enabled, hits, remark, created_at, updated_at FROM platform_redirects ORDER BY id";

async fn list(
    _user: AuthUser,
    State(state): State<Arc<AppState>>,
) -> Result<Json<Value>, ApiError> {
    let rows = sqlx::query_as::<_, Row>(SELECT)
        .fetch_all(&state.db)
        .await
        .map_err(internal)?;
    Ok(ok(rows.iter().map(Row::json).collect::<Vec<_>>()))
}

enum Change {
    Create(Rule),
    Update(i64, Patch),
    Delete(i64),
}

async fn create(
    _user: AuthUser,
    State(state): State<Arc<AppState>>,
    Json(rule): Json<Rule>,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    Ok((
        StatusCode::CREATED,
        apply(state, Change::Create(rule)).await?,
    ))
}

async fn update(
    _user: AuthUser,
    State(state): State<Arc<AppState>>,
    Path(id): Path<i64>,
    Json(patch): Json<Patch>,
) -> Result<Json<Value>, ApiError> {
    apply(state, Change::Update(id, patch)).await
}

async fn delete(
    _user: AuthUser,
    State(state): State<Arc<AppState>>,
    Path(id): Path<i64>,
) -> Result<Json<Value>, ApiError> {
    apply(state, Change::Delete(id)).await
}

fn internal(err: impl std::fmt::Display) -> ApiError {
    ApiError::internal(err.to_string())
}

// 在同一个目录创建独占临时文件。任何写入失败均不会清空上一次的完整规则。
async fn replace_file(path: &FsPath, data: &[u8]) -> std::io::Result<()> {
    let tmp = path.with_extension(format!("{}.tmp", rand::random::<u64>()));
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&tmp)
        .await?;
    let result = async {
        file.write_all(data).await?;
        file.sync_all().await?;
        fs::rename(&tmp, path).await
    }
    .await;
    if result.is_err() {
        let _ = fs::remove_file(&tmp).await;
    }
    result
}

async fn restore(path: &FsPath, previous: Option<&[u8]>) -> Result<(), ApiError> {
    match previous {
        Some(bytes) => replace_file(path, bytes).await,
        None => fs::remove_file(path).await,
    }
    .map_err(internal)
}

async fn apply(state: Arc<AppState>, change: Change) -> Result<Json<Value>, ApiError> {
    // 一次变更覆盖整份 TSV。序列化写操作，客户端断开也要完成提交或回退。
    static WRITES: Mutex<()> = Mutex::const_new(());
    crate::background::spawn_write(async move {
        let _guard = WRITES.lock().await;
        apply_locked(&state, change).await
    })
    .await
    .map_err(internal)?
}

async fn apply_locked(state: &AppState, change: Change) -> Result<Json<Value>, ApiError> {
    let admins = admin_hosts(state).await?;
    let mut tx = state.db.begin().await.map_err(internal)?;
    let mut rows = sqlx::query_as::<_, Row>(sqlx::AssertSqlSafe(format!("{SELECT} FOR UPDATE")))
        .fetch_all(&mut *tx)
        .await
        .map_err(internal)?;
    // 老版本可能同时保存了多条无效规则。允许逐条停用/删除直至全部修复，
    // 始终保留最后一份可用配置。原先合法的规则图仍须拒绝删除后形成的新环。
    let removing = change.removing();
    let repairing = removing && render(&mut rows, &admins).is_err();
    let mut output = mutate(change, &mut rows, &admins, &mut tx).await?;
    if !removing {
        crate::git_backup::reserve(state, output["domain"].as_str())?;
    }
    let content = match render(&mut rows, &admins) {
        Ok(content) => content,
        Err(_) if repairing => {
            tx.commit().await.map_err(internal)?;
            output["reload_ok"] = json!(false);
            output["reload_message"] = json!(
                "修改已保存，仍有旧规则无效或冲突。请继续修复或停用，Nginx 暂时保留上次配置。"
            );
            return Ok(ok(output));
        }
        Err(e) => return Err(e),
    };

    let dir = &state.config.cert_dir;
    fs::create_dir_all(dir).await.map_err(internal)?;
    let path = dir.join(".redirects.tsv");
    let previous = match fs::read(&path).await {
        Ok(bytes) => Some(bytes),
        Err(e) if e.kind() == ErrorKind::NotFound => None,
        Err(e) => return Err(internal(e)),
    };
    replace_file(&path, content.as_bytes())
        .await
        .map_err(internal)?;
    let cmd = &state.config.cert_reload_cmd;
    let applied = match reload_nginx(cmd).await {
        Ok(applied) => applied,
        Err(message) => {
            tracing::error!("redirects: {message}");
            restore(&path, previous.as_deref()).await?;
            return Err(ApiError::new(
                StatusCode::SERVICE_UNAVAILABLE,
                10500,
                "Nginx 重载失败，重定向规则未保存，请检查服务配置",
            ));
        }
    };
    if let Err(err) = tx.commit().await {
        restore(&path, previous.as_deref()).await?;
        if let Err(msg) = reload_nginx(cmd).await {
            tracing::error!("redirects rollback: {msg}");
        }
        return Err(internal(err));
    }
    output["reload_ok"] = json!(applied);
    output["reload_message"] = json!(if applied { RELOADED } else { NOT_RELOADED });
    Ok(ok(output))
}

impl Change {
    fn removing(&self) -> bool {
        match self {
            Self::Delete(_) => true,
            Self::Update(_, patch) => {
                *patch
                    == Patch {
                        enabled: Some(false),
                        ..Patch::default()
                    }
            }
            Self::Create(_) => false,
        }
    }
}

async fn mutate(
    change: Change,
    rows: &mut Vec<Row>,
    admins: &[String],
    db: &mut sqlx::MySqlConnection,
) -> Result<Value, ApiError> {
    let now = Utc::now().naive_utc();
    let removing = change.removing();
    let find = |id| {
        rows.iter()
            .position(|r| r.id == id)
            .ok_or_else(|| ApiError::not_found("重定向规则不存在"))
    };
    match change {
        Change::Create(mut rule) => {
            rule.validate(admins)?;
            let result = sqlx::query(
                "INSERT INTO platform_redirects \
                 (name, domain, source_path, target_url, status_code, enabled, hits, remark, created_at, updated_at) \
                 VALUES (?, ?, ?, ?, ?, ?, 0, ?, ?, ?)",
            )
            .bind(&rule.name).bind(&rule.domain).bind(&rule.source_path).bind(&rule.target_url)
            .bind(rule.status_code).bind(rule.enabled).bind(&rule.remark).bind(now).bind(now)
            .execute(db).await.map_err(internal)?;
            let row = Row {
                id: result.last_insert_id() as i64,
                rule,
                hits: 0,
                created_at: now,
                updated_at: now,
            };
            let output = row.json();
            rows.push(row);
            Ok(output)
        }
        Change::Update(id, patch) => {
            let index = find(id)?;
            let row = &mut rows[index];
            let rule = &mut row.rule;
            if let Some(name) = patch.name {
                rule.name = name;
            }
            if let Some(domain) = patch.domain {
                rule.domain = domain;
            }
            if let Some(path) = patch.source_path {
                rule.source_path = path;
            }
            if let Some(target) = patch.target_url {
                rule.target_url = target;
            }
            if let Some(code) = patch.status_code {
                rule.status_code = code;
            }
            if let Some(enabled) = patch.enabled {
                rule.enabled = enabled;
            }
            if let Some(remark) = patch.remark {
                rule.remark = remark;
            }
            if !removing {
                rule.validate(admins)?;
            }
            row.updated_at = now;
            sqlx::query(
                "UPDATE platform_redirects \
                 SET name=?, domain=?, source_path=?, target_url=?, status_code=?, enabled=?, remark=?, updated_at=? \
                 WHERE id=?",
            )
            .bind(&rule.name).bind(&rule.domain).bind(&rule.source_path).bind(&rule.target_url)
            .bind(rule.status_code).bind(rule.enabled).bind(&rule.remark).bind(now).bind(id)
            .execute(db).await.map_err(internal)?;
            Ok(row.json())
        }
        Change::Delete(id) => {
            rows.remove(find(id)?);
            sqlx::query("DELETE FROM platform_redirects WHERE id = ?")
                .bind(id)
                .execute(db)
                .await
                .map_err(internal)?;
            Ok(json!({ "deleted_id": id }))
        }
    }
}
