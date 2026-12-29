mod archive;
mod dav;
mod history;
mod uploads;
use crate::{
    auth::AuthUser,
    response::{ok, private_response, ApiError},
    secrets::encrypt,
    AppState,
};
use axum::{
    body::Body,
    extract::{Path, Query, State},
    response::{IntoResponse, Response},
    routing::{delete, get, post, put},
    Json, Router,
};
use chrono::{NaiveDateTime, Timelike, Utc};
use dav::Dav;
use history::History;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::{BTreeSet, HashMap},
    path::PathBuf,
    sync::Arc,
    time::Duration,
};
use tokio::sync::Mutex;
type Result<T = Json<Value>> = std::result::Result<T, ApiError>;
type S = Arc<AppState>;
static LOCK: Mutex<()> = Mutex::const_new(());
fn bad(m: impl Into<String>) -> ApiError {
    ApiError::param_invalid(m)
}
fn io(e: impl std::fmt::Display) -> ApiError {
    ApiError::internal(format!("备份操作失败 {e}"))
}
fn ident(s: &str) -> bool {
    !s.is_empty()
        && s.bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-')
}
fn parse(v: &str) -> Result<Value> {
    serde_json::from_str(v).map_err(|_| bad("归档清单或数据损坏"))
}
fn keys(v: &Value) -> BTreeSet<String> {
    v.as_object()
        .map(|m| m.keys().cloned().collect())
        .unwrap_or_default()
}
fn lock() -> Result<tokio::sync::MutexGuard<'static, ()>> {
    LOCK.try_lock()
        .map_err(|_| ApiError::conflict("已有备份或恢复任务在执行"))
}
pub fn router() -> Router<S> {
    Router::new()
        .route("/backup/status", get(status))
        .route("/backup/config", put(configure))
        .route("/backup/test", post(test))
        .route("/backup/run", post(run))
        .route("/backup/sync", post(sync))
        .route("/backup/local-export", post(export))
        .route("/backup/recovery-bundle", post(bundle))
        .route("/backup/records/{id}/preview", get(preview))
        .route("/backup/records/{id}/verify", post(verify))
        .route("/backup/records/{id}/restore", post(restore))
        .route("/backup/records/{id}", delete(remove))
}
#[derive(Serialize, sqlx::FromRow)]
struct Config {
    enabled: bool,
    url: String,
    username: String,
    #[serde(skip)]
    password_encrypted: Option<String>,
    remote_dir: String,
    auto_interval_hours: i32,
    preferred_hour: Option<i32>,
    auto_mode: String,
    full_every_n: i32,
    retention_count: i32,
    include_uploads: bool,
    verify_tls: bool,
    last_backup_at: Option<NaiveDateTime>,
    last_error: Option<String>,
    updated_at: NaiveDateTime,
}
impl Config {
    fn public(&self) -> Value {
        let mut v = json!(self);
        v["has_password"] = json!(self.password_encrypted.is_some());
        v
    }
    fn patch(&mut self, v: &Value) -> Result<()> {
        if let Some(url) = v["url"].as_str() {
            if url.trim() != self.url && !self.url.is_empty() {
                self.password_encrypted = None
            }
            self.url = url.trim().into();
        }
        if let Some(x) = v["username"].as_str() {
            self.username = x.into()
        }
        if let Some(x) = v["remote_dir"].as_str() {
            self.remote_dir = x.into()
        }
        if let Some(x) = v["verify_tls"].as_bool() {
            self.verify_tls = x
        }
        if v["clear_password"] == true {
            self.password_encrypted = None
        }
        if let Some(p) = v["password"].as_str().filter(|p| !p.is_empty()) {
            self.password_encrypted = Some(encrypt(p)?)
        }
        Ok(())
    }
}
async fn config(s: &AppState) -> Result<Config> {
    sqlx::query("INSERT IGNORE INTO webdav_configs (id,url,username,created_at,updated_at) VALUES(1,'','',UTC_TIMESTAMP(),UTC_TIMESTAMP())").execute(&s.db).await?;
    Ok(sqlx::query_as("SELECT * FROM webdav_configs WHERE id=1")
        .fetch_one(&s.db)
        .await?)
}
async fn configure(_: AuthUser, State(s): State<S>, Json(v): Json<Value>) -> Result {
    let _guard = lock()?;
    let mut c = config(&s).await?;
    c.patch(&v)?;
    let enabled = v["enabled"] == true;
    if enabled || !c.url.is_empty() {
        Dav::new(&c)?;
    }
    let interval = v["auto_interval_hours"].as_i64().unwrap_or(24);
    let full = v["full_every_n"].as_i64().unwrap_or(7);
    let keep = v["retention_count"].as_i64().unwrap_or(14);
    let hour = v["preferred_hour"].as_i64();
    let mode = v["auto_mode"].as_str().unwrap_or("incremental");
    if !(0..=720).contains(&interval)
        || !(1..=100).contains(&full)
        || !(1..=200).contains(&keep)
        || hour.is_some_and(|n| !(0..24).contains(&n))
        || !matches!(mode, "full" | "incremental")
    {
        return Err(bad("自动备份参数无效"));
    }
    sqlx::query("UPDATE webdav_configs SET enabled=?,url=?,username=?,password_encrypted=?,remote_dir=?,auto_interval_hours=?,preferred_hour=?,auto_mode=?,full_every_n=?,retention_count=?,include_uploads=?,verify_tls=?,updated_at=UTC_TIMESTAMP() WHERE id=1").bind(enabled).bind(c.url).bind(c.username).bind(c.password_encrypted).bind(c.remote_dir).bind(interval).bind(hour).bind(mode).bind(full).bind(keep).bind(v["include_uploads"]!=false).bind(c.verify_tls).execute(&s.db).await?;
    Ok(ok(config(&s).await?.public()))
}
async fn test(_: AuthUser, State(s): State<S>, Json(v): Json<Value>) -> Result {
    let mut c = config(&s).await?;
    c.patch(&v)?;
    let mut dav = Dav::new(&c)?;
    dav.ensure().await?;
    Ok(ok(
        json!({"ok":true,"target_url":dav.target(),"remote_backup_files":dav.list().await?.len()}),
    ))
}
#[derive(Serialize, sqlx::FromRow)]
struct Record {
    id: i64,
    backup_id: String,
    mode: String,
    trigger: String,
    status: String,
    filename: String,
    base_backup_id: Option<String>,
    parent_backup_id: Option<String>,
    size_bytes: i64,
    db_tables_total: i32,
    db_tables_changed: i32,
    files_total: i32,
    files_changed: i32,
    files_deleted: i32,
    app_version: String,
    alembic_revision: String,
    error_message: Option<String>,
    created_at: NaiveDateTime,
    #[sqlx(default)]
    chain_depth: i64,
    #[sqlx(default)]
    dependents_count: i64,
}
async fn records(s: &AppState) -> Result<Vec<Record>> {
    let mut items:Vec<Record>=sqlx::query_as("SELECT id,backup_id,mode,`trigger`,status,filename,base_backup_id,parent_backup_id,size_bytes,db_tables_total,db_tables_changed,files_total,files_changed,files_deleted,app_version,alembic_revision,error_message,created_at FROM backup_records ORDER BY created_at DESC,id DESC").fetch_all(&s.db).await?;
    let indices = items
        .iter()
        .enumerate()
        .map(|(i, r)| (r.backup_id.clone(), i))
        .collect::<HashMap<_, _>>();
    for i in 0..items.len() {
        let mut current = Some(i);
        let mut seen = BTreeSet::new();
        while let Some(index) = current {
            if !seen.insert(index) {
                break;
            }
            if index != i {
                items[index].dependents_count += 1
            }
            current = items[index]
                .parent_backup_id
                .as_deref()
                .and_then(|p| indices.get(p).copied());
        }
        items[i].chain_depth = seen.len() as i64;
    }
    Ok(items)
}
async fn manifest(s: &AppState, id: &str) -> Result<Value> {
    let raw: String = sqlx::query_scalar(
        "SELECT manifest_json FROM backup_records WHERE backup_id=? AND status='success'",
    )
    .bind(id)
    .fetch_optional(&s.db)
    .await?
    .ok_or_else(|| ApiError::not_found("备份不存在"))?;
    parse(&raw)
}
fn chain<'a>(items: &'a [Record], id: &str) -> Result<Vec<&'a Record>> {
    let mut nodes = vec![];
    let mut next = Some(id);
    while let Some(key) = next {
        let r = items
            .iter()
            .find(|r| r.backup_id == key && r.status == "success")
            .ok_or_else(|| bad("备份链缺失"))?;
        if nodes.len() >= items.len() {
            return Err(bad("备份链循环"));
        }
        next = r.parent_backup_id.as_deref();
        nodes.push(r)
    }
    nodes.reverse();
    if nodes.first().is_none_or(|r| r.mode != "full") {
        return Err(bad("缺少全量备份"));
    }
    if nodes.iter().skip(1).any(|r| {
        r.mode != "incremental"
            || r.base_backup_id
                .as_ref()
                .is_some_and(|base| base != &nodes[0].backup_id)
    }) {
        return Err(bad("增量节点与全量基线不匹配"));
    }
    Ok(nodes)
}
async fn status(_: AuthUser, State(s): State<S>) -> Result {
    let rows = records(&s).await?;
    let cfg = config(&s).await?;
    let history = History::get(&s, &cfg).await?;
    let success: Vec<_> = rows.iter().filter(|r| r.status == "success").collect();
    Ok(ok(json!({
        "config":cfg.public(), "total_backups":success.len(),
        "total_bytes":success.iter().map(|r|r.size_bytes).sum::<i64>(),
        "latest_backup":success.first(), "records":rows,
        "integrity_checks":history.checks,"restore_history":history.restores
    })))
}
async fn export(user: AuthUser, State(s): State<S>, Json(v): Json<Value>) -> Result<Response> {
    let _guard = lock()?;
    let tmp = tempfile::tempdir().map_err(io)?;
    let (_, name) = archive::snapshot(&s, tmp.path(), &Value::Null, v["include_uploads"] != false)
        .await?
        .ok_or_else(|| io("全量快照未生成"))?;
    let f = tokio::fs::File::open(tmp.path().join(&name))
        .await
        .map_err(io)?;
    crate::operations::audit(
        &s,
        "backup",
        "local_snapshot_export",
        &user.username,
        "",
        &name,
        "",
    )
    .await;
    let mut res = Body::from_stream(tokio_util::io::ReaderStream::new(f)).into_response();
    res.headers_mut()
        .insert("content-type", "application/gzip".parse().unwrap());
    res.headers_mut()
        .insert("cache-control", "private, no-store".parse().unwrap());
    res.headers_mut().insert(
        "content-disposition",
        format!("attachment; filename=\"{name}\"")
            .parse()
            .map_err(io)?,
    );
    Ok(res)
}
async fn bundle(user: AuthUser, State(s): State<S>, Json(v): Json<Value>) -> Result<Response> {
    let hash: Option<String> = sqlx::query_scalar("SELECT password_hash FROM users WHERE id=?")
        .bind(user.id)
        .fetch_one(&s.db)
        .await?;
    let pass = v["password"].as_str().unwrap_or_default().to_owned();
    if !tokio::task::spawn_blocking(move || {
        hash.is_some_and(|h| crate::identity::verify_password(&pass, &h))
    })
    .await
    .map_err(io)?
    {
        return Err(ApiError::forbidden("密码验证失败"));
    }
    let f = std::env::var("FERNET_KEY").map_err(io)?;
    let k = &s.config.secret_key;
    crate::operations::audit(
        &s,
        "backup",
        "recovery_bundle_export",
        &user.username,
        "",
        "",
        "",
    )
    .await;
    Ok(private_response(
        json!({"exported_at":Utc::now(),"app_name":s.config.app_name,"site_domain":s.config.site_domain,"rp_origin":std::env::var("RP_ORIGIN").unwrap_or_default(),"secrets":{"FERNET_KEY":f,"SECRET_KEY":k},"secrets_env_snippet":format!("FERNET_KEY={f}\nSECRET_KEY={k}\n"),"restore_guide":["请离线保存，恢复前先配置相同密钥。"]}),
    ))
}
async fn insert(s: &AppState, m: &Value, filename: &str, len: u64, trigger: &str) -> Result<()> {
    if m["format_version"] != 1 || !m["include_uploads"].is_boolean() {
        return Err(bad("不支持此备份格式"));
    }
    let id = m["backup_id"]
        .as_str()
        .filter(|id| ident(id) && id.len() <= 64)
        .ok_or_else(|| bad("无效备份 ID"))?;
    let mode = m["mode"]
        .as_str()
        .filter(|t| matches!(*t, "incremental" | "full"))
        .ok_or_else(|| bad("备份类型无效"))?;
    let at = chrono::DateTime::parse_from_rfc3339(m["created_at"].as_str().unwrap_or_default())
        .map_err(|_| bad("创建时间无效"))?
        .naive_utc();
    let tbl = m["db_tables"]
        .as_object()
        .ok_or_else(|| bad("缺少表清单"))?;
    let dirty = tbl.values().filter(|t| t["changed"] == true).count();
    sqlx::query("INSERT INTO backup_records(backup_id,mode,`trigger`,status,filename,base_backup_id,parent_backup_id,size_bytes,db_tables_total,db_tables_changed,files_total,files_changed,files_deleted,app_version,alembic_revision,manifest_json,created_at) VALUES(?,?,?,'success',?,?,?,?,?,?,?,?,?,?,?,?,?)")
 .bind(id).bind(mode).bind(trigger).bind(filename).bind(m["base_backup_id"].as_str()).bind(m["parent_backup_id"].as_str()).bind(len).bind(tbl.len() as i32).bind(dirty as i32).bind(keys(&m["files"]).len() as i32).bind(m["files_changed"].as_array().map_or(0,Vec::len) as i32).bind(m["files_deleted"].as_array().map_or(0,Vec::len) as i32).bind(m["app_version"].as_str().unwrap_or("")).bind(m["alembic_revision"].as_str().unwrap_or("")).bind(m.to_string()).bind(at).execute(&s.db).await?;
    Ok(())
}
async fn sync(_: AuthUser, State(s): State<S>) -> Result {
    let _guard = lock()?;
    let mut dav = Dav::new(&config(&s).await?)?;
    dav.ensure().await?;
    let list = dav.list().await?;
    let existing: Vec<String> =
        sqlx::query_scalar("SELECT filename FROM backup_records WHERE status='success'")
            .fetch_all(&s.db)
            .await?;
    let mut imported = 0;
    let mut errors = vec![];
    let mut skipped = 0;
    let tmp = tempfile::tempdir().map_err(io)?;
    let path = tmp.path().join("sync.tar.gz");
    for (name, size) in &list {
        if existing.contains(name) {
            skipped += 1;
            continue;
        }
        let result: Result<()> = async {
            dav.get(name, &path, i64::try_from(*size).map_err(io)?)
                .await?;
            let m = parse(&qingci_accel::backup::read_manifest_core(&path).map_err(io)?)?;
            insert(&s, &m, name, path.metadata().map_err(io)?.len(), "synced").await
        }
        .await;
        if result.is_ok() {
            imported += 1
        } else {
            errors.push(format!("{name} 清单读取或导入失败"))
        }
    }
    Ok(ok(
        json!({"remote_total":list.len(),"imported":imported,"errors":errors,"skipped":skipped}),
    ))
}
async fn run(_: AuthUser, State(s): State<S>, Json(v): Json<Value>) -> Result {
    let c = config(&s).await?;
    execute(
        &s,
        &c,
        v["mode"] != "full",
        v["include_uploads"].as_bool().unwrap_or(c.include_uploads),
        "manual",
    )
    .await
}
pub async fn run_configured(s: &AppState) -> Result {
    let c = config(s).await?;
    if c.url.is_empty() {
        return Err(bad("请先配置 WebDAV 地址"));
    }
    execute(s, &c, c.auto_mode != "full", c.include_uploads, "manual").await
}

fn remote_matches(record: &Record, remote: &HashMap<String, u64>) -> bool {
    record.size_bytes > 0 && remote.get(&record.filename) == Some(&(record.size_bytes as u64))
}

async fn baseline(
    s: &AppState,
    c: &Config,
    dav: &Dav,
    existing: &[Record],
    history: &History,
    uploads: bool,
) -> Result<Value> {
    let Some(rec) = existing.iter().find(|r| r.status == "success") else {
        return Ok(Value::Null);
    };
    if rec.chain_depth >= i64::from(c.full_every_n) {
        return Ok(Value::Null);
    }
    let Ok(nodes) = chain(existing, &rec.backup_id) else {
        return Ok(Value::Null);
    };
    let prev = manifest(s, &rec.backup_id).await?;
    if prev["include_uploads"] != uploads || prev["alembic_revision"] != crate::schema::VERSION {
        return Ok(Value::Null);
    }
    // A server change or an out-of-band deletion cannot produce a new
    // incremental that depends on a missing remote ancestor.
    let remote = dav.list().await?.into_iter().collect::<HashMap<_, _>>();
    if nodes
        .iter()
        .any(|r| history.failed(&r.backup_id) || !remote_matches(r, &remote))
    {
        return Ok(Value::Null);
    }
    Ok(prev)
}

async fn prune(
    s: &AppState,
    dav: &Dav,
    all: &[Record],
    count: usize,
    newest: &str,
    history: &History,
) -> Result<usize> {
    let mut keep = BTreeSet::new();
    for record in all.iter().filter(|r| r.status == "success").take(count) {
        for node in chain(all, &record.backup_id)? {
            keep.insert(node.backup_id.as_str());
        }
    }
    let mut expired = all
        .iter()
        .filter(|r| !keep.contains(r.backup_id.as_str()) && r.status == "success")
        .collect::<Vec<_>>();
    if expired.is_empty() {
        return Ok(0);
    }
    // Clock skew or missing remote files: never remove the new archive,
    // or prune against a retention set that cannot be proven present.
    let remote = dav.list().await?.into_iter().collect::<HashMap<_, _>>();
    if !keep.contains(newest)
        || all.iter().any(|r| {
            keep.contains(r.backup_id.as_str())
                && (history.failed(&r.backup_id) || !remote_matches(r, &remote))
        })
    {
        return Err(bad("保留节点未在远端确认，已停止轮换"));
    }
    // Don't remove an ancestor if its dependent archive has been modified,
    // moved to a different server, or is otherwise unsafe to retire.
    for record in expired
        .iter()
        .filter(|r| history.failed(&r.backup_id) || !remote_matches(r, &remote))
    {
        for node in chain(all, &record.backup_id)? {
            keep.insert(node.backup_id.as_str());
        }
    }
    expired.sort_by_key(|r| std::cmp::Reverse(r.chain_depth));
    let mut pruned = 0;
    for r in expired {
        if keep.contains(r.backup_id.as_str()) {
            continue;
        }
        dav.delete(&r.filename).await?;
        sqlx::query("DELETE FROM backup_records WHERE id=?")
            .bind(r.id)
            .execute(&s.db)
            .await?;
        pruned += 1;
    }
    Ok(pruned)
}

async fn execute(s: &AppState, c: &Config, inc: bool, uploads: bool, trigger: &str) -> Result {
    let _guard = lock()?;
    let mut dav = Dav::new(c)?;
    dav.ensure().await?;
    let existing = records(s).await?;
    let history = History::get(s, c).await?;
    let parent = if inc {
        baseline(s, c, &dav, &existing, &history, uploads).await?
    } else {
        Value::Null
    };
    let tmp = tempfile::tempdir().map_err(io)?;
    let snapshot = archive::snapshot(s, tmp.path(), &parent, uploads).await?;
    let skipped = snapshot.is_none();
    let id = if let Some((m, name)) = snapshot {
        let path = tmp.path().join(&name);
        dav.put(&name, &path).await?;
        insert(s, &m, &name, path.metadata().map_err(io)?.len(), trigger).await?;
        m["backup_id"].clone()
    } else {
        parent["backup_id"].clone()
    };
    // A no-op still completes this scheduling interval. The timestamp on
    // the latest archive itself always remains the actual creation time.
    sqlx::query(
        "UPDATE webdav_configs SET last_backup_at=UTC_TIMESTAMP(),last_error=NULL WHERE id=1",
    )
    .execute(&s.db)
    .await?;
    let all = if skipped { existing } else { records(s).await? };
    let record = all
        .iter()
        .find(|r| r.backup_id == id)
        .ok_or_else(|| bad("未找到备份记录"))?;
    let cleanup = prune(
        s,
        &dav,
        &all,
        c.retention_count as usize,
        &record.backup_id,
        &history,
    )
    .await;
    let prune_warning = cleanup.is_err();
    if let Err(error) = &cleanup {
        tracing::warn!("WebDAV 备份已完成，旧包清理未完成 {error:?}");
    }
    Ok(ok(json!({
        "record":record, "skipped":skipped, "fallback_to_full":inc&&parent.is_null(),
        "pruned_count":cleanup.unwrap_or_default(), "prune_warning":prune_warning,
    })))
}
async fn preview(_: AuthUser, State(s): State<S>, Path(id): Path<String>) -> Result {
    let all = records(&s).await?;
    let chain = chain(&all, &id)?;
    let m = manifest(&s, &id).await?;
    let existing = archive::schema(&s)
        .await?
        .into_keys()
        .collect::<BTreeSet<_>>();
    let tbl = keys(&m["db_tables"]);
    let restore = tbl.intersection(&existing).collect::<Vec<_>>();
    let files = if m["include_uploads"] == true {
        let want = keys(&m["files"]);
        let root = s.config.upload_dir.clone();
        let now = keys(&parse(
            &tokio::task::spawn_blocking(move || {
                qingci_accel::backup::scan_uploads_dir_core(&root, "{}")
            })
            .await
            .map_err(io)?
            .map_err(io)?,
        )?);
        json!({"add":want.difference(&now).count(),"replace":want.intersection(&now).count(),"remove":now.difference(&want).count()})
    } else {
        Value::Null
    };
    Ok(ok(
        json!({"chain":chain.iter().map(|r|&r.backup_id).collect::<Vec<_>>(),"tables":restore.len(),"security_tables":restore.into_iter().filter(|t|archive::SECURITY.contains(&t.as_str())).collect::<Vec<_>>(),"preserved_tables":existing.difference(&tbl).collect::<Vec<_>>(),"skipped_tables":tbl.difference(&existing).collect::<Vec<_>>(),"uploads":files}),
    ))
}
struct Download {
    temp: tempfile::TempDir,
    paths: Vec<PathBuf>,
    target: Value,
}
async fn download(s: &AppState, c: &Config, id: &str) -> Result<Download> {
    let all = records(s).await?;
    let chain = chain(&all, id)?;
    let mut dav = Dav::new(c)?;
    dav.open_readonly().await?;
    let temp = tempfile::tempdir().map_err(io)?;
    let mut paths = vec![];
    let mut target = Value::Null;
    for r in chain {
        let path = temp.path().join(format!("{}.tar.gz", paths.len()));
        dav.get(&r.filename, &path, r.size_bytes).await?;
        let copy = path.clone();
        let remote = tokio::task::spawn_blocking(move || {
            parse(&qingci_accel::backup::read_manifest_core(&copy).map_err(bad)?)
        })
        .await
        .map_err(io)??;
        if remote["backup_id"] != r.backup_id || remote != manifest(s, &r.backup_id).await? {
            return Err(bad("远端备份清单与本地不一致"));
        }
        paths.push(path);
        target = remote;
    }
    Ok(Download {
        temp,
        paths,
        target,
    })
}

async fn verify(_: AuthUser, State(s): State<S>, Path(id): Path<String>) -> Result {
    let _guard = lock()?;
    if !ident(&id) || id.len() > 64 {
        return Err(bad("无效备份 ID"));
    }
    let cfg = config(&s).await?;
    let mut history = History::get(&s, &cfg).await?;
    let result: Result<Value> = async {
        let download = download(&s, &cfg, &id).await?;
        tokio::task::spawn_blocking(move || {
            archive::verify(&download.paths, &download.target, download.temp.path())
        })
        .await
        .map_err(io)?
    }
    .await;
    history.check(
        &id,
        result
            .as_ref()
            .ok()
            .and_then(|r| r["credentials_readable"].as_bool()),
    );
    history.save(&s).await;
    result.map(ok)
}

async fn restore(
    user: AuthUser,
    State(s): State<S>,
    Path(id): Path<String>,
    Json(v): Json<Value>,
) -> Result {
    let guard = lock()?;
    if !ident(&id) || id.len() > 64 {
        return Err(bad("无效备份 ID"));
    }
    if !v.is_object()
        || ["restore_db", "restore_uploads", "preserve_security"]
            .iter()
            .any(|key| v.get(*key).is_some_and(|x| !x.is_boolean()))
        || (v["restore_db"] == false && v["restore_uploads"] == false)
    {
        return Err(bad("请选择恢复内容"));
    }
    let cfg = config(&s).await?;
    let mut history = History::get(&s, &cfg).await?;
    let download = match download(&s, &cfg, &id).await {
        Ok(download) => download,
        Err(err) => {
            history.restored(&id, &v, false);
            history.save(&s).await;
            return Err(err);
        }
    };
    // An HTTP disconnect cannot safely cancel an in-flight COMMIT. Keep
    // ownership of the archive directory and lock through the entire switch.
    tokio::spawn(async move {
        let (_guard, _tmp) = (guard, download.temp);
        let result = archive::restore(&s, download.paths, download.target, &v).await;
        history.restored(&id, &v, result.is_ok());
        history.save(&s).await;
        let mut result = result?;
        result["backup_id"] = json!(id);
        crate::operations::audit(&s, "backup", "backup_restore", &user.username, "", &id, "").await;
        crate::indexer::schedule(s);
        Ok(ok(result))
    })
    .await
    .map_err(io)?
}
#[derive(Deserialize)]
struct Options {
    cascade: Option<bool>,
    delete_remote: Option<bool>,
}
async fn remove(
    _: AuthUser,
    State(s): State<S>,
    Path(id): Path<String>,
    Query(q): Query<Options>,
) -> Result {
    let _guard = lock()?;
    let mut all = records(&s).await?;
    if !all.iter().any(|i| i.backup_id == id) {
        return Err(ApiError::not_found("备份不存在"));
    }
    let mut ids = BTreeSet::from([id]);
    loop {
        let n = ids.len();
        for r in &all {
            if r.parent_backup_id.as_ref().is_some_and(|p| ids.contains(p)) {
                ids.insert(r.backup_id.clone());
            }
        }
        if ids.len() == n {
            break;
        }
    }
    if q.cascade != Some(true) && ids.len() > 1 {
        return Err(ApiError::conflict("存在依赖此节点的增量备份"));
    }
    let dav = if q.delete_remote != Some(false) {
        let mut d = Dav::new(&config(&s).await?)?;
        d.ensure().await?;
        Some(d)
    } else {
        None
    };
    all.sort_by_key(|r| std::cmp::Reverse(r.chain_depth));
    for r in all.iter().filter(|r| ids.contains(&r.backup_id)) {
        if let Some(d) = &dav {
            d.delete(&r.filename).await?
        }
        sqlx::query("DELETE FROM backup_records WHERE id=?")
            .bind(r.id)
            .execute(&s.db)
            .await?;
    }
    Ok(ok(json!({"deleted_ids":ids,"deleted_count":ids.len()})))
}
pub fn start(s: S) {
    tokio::spawn(async move {
        loop {
            sleep_before_poll().await;
            let Ok(c) = config(&s).await else { continue };
            if !c.enabled || c.auto_interval_hours == 0 {
                continue;
            }
            let now = Utc::now();
            if c.last_backup_at.is_some_and(|t| {
                now.naive_utc() - t < chrono::Duration::hours(c.auto_interval_hours.into())
            }) || c
                .preferred_hour
                .is_some_and(|h| (now.hour() + 8) % 24 != h as u32)
            {
                continue;
            }
            let result = execute(&s, &c, c.auto_mode != "full", c.include_uploads, "auto").await;
            let detail = match &result {
                Ok(r) if r.0["data"]["skipped"] == true => "无变更，复用原备份",
                Ok(_) => "自动备份完成",
                Err(_) => "自动备份失败，请检查 WebDAV 配置",
            };
            crate::operations::record_job(&s, "webdav", "auto", result.is_ok(), detail).await;
            if result.is_err() {
                let _=sqlx::query("UPDATE webdav_configs SET last_error='自动备份失败，请检查 WebDAV 配置和访问权限' WHERE id=1").execute(&s.db).await;
                crate::operations::alert(&s, "backup_failed", "自动备份失败", "请检查 WebDAV 配置")
                    .await;
                tokio::time::sleep(Duration::from_secs(1800)).await;
            }
        }
    });
}
async fn sleep_before_poll() {
    tokio::time::sleep(Duration::from_secs(60)).await
}
