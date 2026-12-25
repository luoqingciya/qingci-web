use crate::{
    auth::AuthUser,
    identity::Client,
    response::{ok, private_response, ApiError},
    secrets::{decrypt, encrypt},
    AppState,
};
use axum::{
    extract::{Path, State},
    http::StatusCode,
    response::Response,
    routing::{get, post, put},
    Json, Router,
};
use chrono::NaiveDateTime;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::sync::Arc;
type S = Arc<AppState>;
type Result<T = Json<Value>> = std::result::Result<T, ApiError>;
pub fn router() -> Router<S> {
    Router::new()
        .route("/api/shell/hosts", get(hosts).post(create))
        .route("/api/shell/hosts/{id}", put(update).delete(delete))
        .route("/api/shell/hosts/{id}/fingerprint", post(pin).delete(clear))
        .route("/api/shell/snippets", get(snippets).post(new_snippet))
        .route(
            "/api/shell/snippets/{id}",
            put(edit_snippet).delete(remove_snippet),
        )
        .route("/api/shell/ticket", post(ticket))
}
#[derive(Serialize, sqlx::FromRow)]
struct Host {
    id: i64,
    name: String,
    host: String,
    group_name: String,
    port: i32,
    username: String,
    auth_type: String,
    host_key_fingerprint: Option<String>,
    created_at: NaiveDateTime,
    updated_at: NaiveDateTime,
    #[serde(skip)]
    secret_encrypted: Option<String>,
    #[serde(skip)]
    passphrase_encrypted: Option<String>,
    #[serde(skip)]
    jump_host_id: Option<i64>,
}
impl Host {
    fn public(&self) -> Value {
        let mut v = json!(self);
        v["has_secret"] = json!(self.secret_encrypted.is_some());
        v["has_passphrase"] = json!(self.passphrase_encrypted.is_some());
        v
    }
}
async fn host(s: &S, id: i64) -> Result<Host> {
    Ok(sqlx::query_as("SELECT * FROM ssh_hosts WHERE id=?")
        .bind(id)
        .fetch_one(&s.db)
        .await?)
}
fn bad() -> ApiError {
    ApiError::param_invalid("请检查连接或命令参数")
}
fn text<'a>(v: &'a Value, k: &str, n: usize) -> Result<&'a str> {
    v[k].as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty() && s.chars().count() <= n)
        .ok_or_else(bad)
}
async fn hosts(_: AuthUser, State(s): State<S>) -> Result {
    let rows: Vec<Host> =
        sqlx::query_as("SELECT * FROM ssh_hosts ORDER BY updated_at DESC,id DESC")
            .fetch_all(&s.db)
            .await?;
    Ok(ok(rows.iter().map(Host::public).collect::<Vec<_>>()))
}
fn overlay(mut old: Value, v: Value) -> Result<Value> {
    for (k, val) in v.as_object().ok_or_else(bad)? {
        if !val.is_null() {
            old[k] = val.clone()
        }
    }
    Ok(old)
}
fn secret(v: &Value, k: &str, prev: Option<String>) -> Result<Option<String>> {
    match v.get(k) {
        Some(t) if t == "" => Ok(None),
        Some(t) => encrypt(t.as_str().filter(|x| x.len() <= 16384).ok_or_else(bad)?).map(Some),
        None => Ok(prev),
    }
}
async fn save(s: S, prev: Option<Host>, v: Value) -> Result {
    let mut secret_old = None;
    let mut pass_old = None;
    let defaults = prev.as_ref().map(|p| p.public()).unwrap_or_else(
        || json!({"username":"root","port":22,"auth_type":"password","group_name":"默认"}),
    );
    let data = overlay(defaults, v)?;
    let name = text(&data, "name", 100)?;
    let group = text(&data, "group_name", 40)?;
    let addr = text(&data, "host", 255)?;
    let user = text(&data, "username", 100)?;
    let port = data["port"]
        .as_i64()
        .filter(|p| (1..=65535).contains(p))
        .ok_or_else(bad)?;
    let ty = text(&data, "auth_type", 16)?;
    if !matches!(ty, "key" | "password") {
        return Err(bad());
    }
    let key = prev.as_ref().map(|p| p.id);
    if let Some(p) = prev {
        // 修改地址、端口或用户名不能把旧密码或私钥带给另一台主机。
        if p.auth_type == ty && p.host == addr && p.port as i64 == port && p.username == user {
            secret_old = p.secret_encrypted;
            pass_old = p.passphrase_encrypted
        } else if p.secret_encrypted.is_some() && data.get("secret").is_none() {
            return Err(ApiError::param_invalid(
                "修改连接目标或认证方式时请重新输入凭据，或提交空字符串明确移除旧凭据",
            ));
        }
    }
    let secret_data = secret(&data, "secret", secret_old)?;
    let pass = if ty == "key" {
        secret(&data, "passphrase", pass_old)?
    } else {
        None
    };
    let stmt = if key.is_some() {
        "UPDATE ssh_hosts SET host_key_fingerprint=IF(host=? AND port=?,host_key_fingerprint,NULL),jump_host_id=NULL,name=?,group_name=?,host=?,port=?,username=?,auth_type=?,secret_encrypted=?,passphrase_encrypted=?,updated_at=UTC_TIMESTAMP() WHERE id=?"
    } else {
        "INSERT INTO ssh_hosts(name,group_name,host,port,username,auth_type,secret_encrypted,passphrase_encrypted,created_at,updated_at) VALUES(?,?,?,?,?,?,?,?,UTC_TIMESTAMP(),UTC_TIMESTAMP())"
    };
    let mut q = sqlx::query(stmt);
    if key.is_some() {
        q = q.bind(addr).bind(port)
    }
    q = q
        .bind(name)
        .bind(group)
        .bind(addr)
        .bind(port)
        .bind(user)
        .bind(ty)
        .bind(secret_data)
        .bind(pass);
    if let Some(i) = key {
        q = q.bind(i)
    }
    let r = q.execute(&s.db).await?;
    Ok(ok(host(&s, key.unwrap_or(r.last_insert_id() as i64))
        .await?
        .public()))
}
async fn create(
    _: AuthUser,
    State(s): State<S>,
    Json(v): Json<Value>,
) -> Result<(StatusCode, Json<Value>)> {
    Ok((StatusCode::CREATED, save(s, None, v).await?))
}
async fn update(
    _: AuthUser,
    State(s): State<S>,
    Path(id): Path<i64>,
    Json(v): Json<Value>,
) -> Result {
    let old = host(&s, id).await?;
    save(s, Some(old), v).await
}
async fn delete(_: AuthUser, State(s): State<S>, Path(id): Path<i64>) -> Result {
    sqlx::query("DELETE FROM ssh_hosts WHERE id=?")
        .bind(id)
        .execute(&s.db)
        .await?;
    Ok(ok(Value::Null))
}
async fn pin(_: AuthUser, State(s): State<S>, Path(id): Path<i64>, Json(v): Json<Value>) -> Result {
    let fp = text(&v, "fingerprint", 128)?;
    if !fp.starts_with("SHA256:") || fp.len() < 8 {
        return Err(bad());
    }
    sqlx::query("UPDATE ssh_hosts SET host_key_fingerprint=?,updated_at=UTC_TIMESTAMP() WHERE id=? AND host_key_fingerprint IS NULL").bind(fp).bind(id).execute(&s.db).await?;
    let r = host(&s, id).await?;
    if r.host_key_fingerprint.as_deref() != Some(fp) {
        return Err(ApiError::conflict("主机指纹不同，请先手动重置"));
    }
    Ok(ok(r.public()))
}
async fn clear(_: AuthUser, State(s): State<S>, Path(id): Path<i64>) -> Result {
    sqlx::query(
        "UPDATE ssh_hosts SET host_key_fingerprint=NULL,updated_at=UTC_TIMESTAMP() WHERE id=?",
    )
    .bind(id)
    .execute(&s.db)
    .await?;
    Ok(ok(host(&s, id).await?.public()))
}
#[derive(Deserialize)]
struct Request {
    host_id: Option<i64>,
    host: Option<String>,
    port: Option<u16>,
    username: Option<String>,
    auth_type: Option<String>,
    password: Option<String>,
    passphrase: Option<String>,
    private_key: Option<String>,
    cols: Option<u32>,
    rows: Option<u32>,
}
async fn ticket(
    user: AuthUser,
    State(s): State<S>,
    client: Client,
    Json(q): Json<Request>,
) -> Result<Response> {
    let saved = match q.host_id {
        None => None,
        Some(id) => Some(host(&s, id).await?),
    };
    let saved = saved.as_ref();
    if saved.is_some_and(|p| p.jump_host_id.is_some()) {
        return Err(ApiError::param_invalid("请先确认并保存直连配置"));
    }
    let addr = q
        .host
        .as_deref()
        .or_else(|| saved.map(|p| p.host.as_str()))
        .ok_or_else(bad)?;
    let port = q
        .port
        .or_else(|| saved.map(|p| p.port as u16))
        .unwrap_or(22);
    let username = q
        .username
        .as_deref()
        .or_else(|| saved.map(|p| p.username.as_str()))
        .unwrap_or("root");
    let ty = q
        .auth_type
        .as_deref()
        .or_else(|| saved.map(|p| p.auth_type.as_str()))
        .unwrap_or("password");
    let (cols, rows) = (q.cols.unwrap_or(100), q.rows.unwrap_or(30));
    if port == 0
        || addr.trim().is_empty()
        || addr.len() > 255
        || username.trim().is_empty()
        || username.len() > 100
        || !(20..=400).contains(&cols)
        || !(5..=200).contains(&rows)
        || !matches!(ty, "password" | "key")
    {
        return Err(bad());
    }
    let same = saved.filter(|p| p.host == addr && p.port == i32::from(port));
    let reusable = same.filter(|p| p.username == username && p.auth_type == ty);
    let resolve = |given: Option<String>, old: Option<&str>| -> Result<Option<String>> {
        if let Some(v) = given.filter(|p| !p.is_empty()) {
            if v.len() > 16384 {
                return Err(bad());
            }
            Ok(Some(v))
        } else {
            old.map(decrypt).transpose()
        }
    };
    let secret = reusable.and_then(|p| p.secret_encrypted.as_deref());
    let (password, key, pass) = if ty == "key" {
        let key = resolve(q.private_key, secret)?.ok_or_else(bad)?;
        (
            None,
            Some(key),
            resolve(
                q.passphrase,
                reusable.and_then(|p| p.passphrase_encrypted.as_deref()),
            )?,
        )
    } else {
        (resolve(q.password, secret)?, None, None)
    };
    let payload = json!({"host":addr,"port":port,"username":username,"auth_type":ty,"password":password,"private_key":key,"passphrase":pass,"expected_fingerprint":same.and_then(|p|p.host_key_fingerprint.as_ref()),"host_id":same.map(|p|p.id),"cols":cols,"rows":rows});
    let res = crate::webssh::issue(&s.webssh, client.current_hash()?, payload)?;
    crate::operations::audit(
        &s,
        "shell",
        "ssh_ticket_issue",
        &user.username,
        &client.ip,
        &format!("{username}@{addr}:{port}"),
        ty,
    )
    .await;
    Ok(private_response(res))
}
#[derive(Serialize, sqlx::FromRow)]
struct Snippet {
    id: i64,
    name: String,
    command: String,
    category: String,
    sort_order: i32,
    created_at: NaiveDateTime,
    updated_at: NaiveDateTime,
}
async fn snippets(_: AuthUser, State(s): State<S>) -> Result {
    Ok(ok(sqlx::query_as::<_, Snippet>(
        "SELECT * FROM shell_snippets ORDER BY sort_order,updated_at DESC",
    )
    .fetch_all(&s.db)
    .await?))
}
async fn snippet(s: S, id: Option<i64>, patch: Value) -> Result {
    let prev = if let Some(key) = id {
        json!(
            sqlx::query_as::<_, Snippet>("SELECT * FROM shell_snippets WHERE id=?")
                .bind(key)
                .fetch_one(&s.db)
                .await?
        )
    } else {
        json!({"sort_order":0,"category":"自定义"})
    };
    let v = overlay(prev, patch)?;
    let sql = if id.is_some() {
        "UPDATE shell_snippets SET name=?,command=?,category=?,sort_order=?,updated_at=UTC_TIMESTAMP() WHERE id=?"
    } else {
        "INSERT INTO shell_snippets(name,command,category,sort_order,created_at,updated_at) VALUES(?,?,?,?,UTC_TIMESTAMP(),UTC_TIMESTAMP())"
    };
    let mut q = sqlx::query(sql)
        .bind(text(&v, "name", 80)?)
        .bind(text(&v, "command", 4000)?)
        .bind(text(&v, "category", 40)?)
        .bind(
            v["sort_order"]
                .as_i64()
                .filter(|x| (0..=9999).contains(x))
                .ok_or_else(bad)?,
        );
    if let Some(i) = id {
        q = q.bind(i)
    }
    let r = q.execute(&s.db).await?;
    Ok(ok(sqlx::query_as::<_, Snippet>(
        "SELECT * FROM shell_snippets WHERE id=?",
    )
    .bind(id.unwrap_or(r.last_insert_id() as i64))
    .fetch_one(&s.db)
    .await?))
}
async fn new_snippet(
    _: AuthUser,
    State(s): State<S>,
    Json(v): Json<Value>,
) -> Result<(StatusCode, Json<Value>)> {
    Ok((StatusCode::CREATED, snippet(s, None, v).await?))
}
async fn edit_snippet(
    _: AuthUser,
    State(s): State<S>,
    Path(i): Path<i64>,
    Json(v): Json<Value>,
) -> Result {
    snippet(s, Some(i), v).await
}
async fn remove_snippet(_: AuthUser, State(s): State<S>, Path(i): Path<i64>) -> Result {
    sqlx::query("DELETE FROM shell_snippets WHERE id=?")
        .bind(i)
        .execute(&s.db)
        .await?;
    Ok(ok(Value::Null))
}
