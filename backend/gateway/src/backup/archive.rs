//! Compatible format_version=1 snapshots. Table identifiers originate in the local schema
//! and all imported values are bound parameters. Verify every part before starting replacement.
use super::*;
use base64::{engine::general_purpose::STANDARD, Engine};
use futures_util::TryStreamExt;
use qingci_accel::backup::*;
use sha2::{Digest, Sha256};
use sqlx::{Connection, MySql, QueryBuilder};
use std::{
    collections::{BTreeMap, HashMap},
    fs::File,
    io::{BufRead, BufReader, Write},
    path::PathBuf,
};
type Schema = BTreeMap<String, BTreeMap<String, String>>;
const EXCLUDED: &[&str] = &[
    "alembic_version",
    "ai_usage",    // Local request metadata is never exported.
    "page_visits", // Ephemeral daily visitor tokens stay local.
    "webdav_configs",
    "backup_records",
    "login_ip_windows",
    "login_rate_buckets",
];
pub const SECURITY: &[&str] = &[
    "ai_providers",
    "ai_routes",
    "ai_keys",
    "totp_secrets",
    "ssh_hosts",
    "ssl_certificates",
    "ssl_dns_accounts",
    "ssl_acme_accounts",
    "ops_alert_configs",
    "ops_kv_state",
    "users",
    "passkey_credentials",
    "passkey_challenges",
    "pending_2fa_tokens",
    "recovery_codes",
    "sessions",
];
pub async fn schema(s: &AppState) -> Result<Schema> {
    schema_on(&mut *s.db.acquire().await?).await
}
async fn schema_on(conn: &mut sqlx::MySqlConnection) -> Result<Schema> {
    let columns:Vec<(String,String,String)>=sqlx::query_as("SELECT CAST(TABLE_NAME AS CHAR CHARACTER SET utf8mb4), CAST(COLUMN_NAME AS CHAR CHARACTER SET utf8mb4), CAST(DATA_TYPE AS CHAR CHARACTER SET utf8mb4) FROM information_schema.columns WHERE table_schema=DATABASE()").fetch_all(conn).await?;
    let mut schema = Schema::new();
    for (tbl, name, kind) in columns {
        if EXCLUDED.contains(&tbl.as_str())
            || !ident(&tbl)
            || !ident(&name)
            || !include_str!("../schema.sql").contains(&format!("CREATE TABLE `{tbl}`"))
        {
            continue;
        }
        schema.entry(tbl).or_default().insert(name, kind);
    }
    if schema.is_empty() {
        return Err(bad("数据库中没有可备份的业务表"));
    }
    Ok(schema)
}
// MySQL's JSON_OBJECT encodes raw binary values as "base64:type...".
// Keep all binary columns in the version 1 archive's explicit bytes format.
fn is_binary(kind: &str) -> bool {
    matches!(
        kind,
        "binary" | "varbinary" | "tinyblob" | "blob" | "mediumblob" | "longblob"
    )
}
fn column(col: &str, kind: &str) -> String {
    let ident = format!("`{col}`");
    let val = match kind {
        "datetime" | "timestamp" => {
            format!("JSON_OBJECT('__t__','datetime','v',DATE_FORMAT({ident},'%Y-%m-%dT%H:%i:%s'))")
        }
        "date" | "time" | "decimal" => {
            format!("JSON_OBJECT('__t__','{kind}','v',CAST({ident} AS CHAR))")
        }
        kind if is_binary(kind) => {
            format!("JSON_OBJECT('__t__','bytes','v',REPLACE(TO_BASE64({ident}),CHAR(10),''))")
        }
        "json" => format!("CAST({ident} AS CHAR CHARACTER SET utf8mb4)"),
        _ => return format!("'{col}',{ident}"),
    };
    format!("'{col}',IF({ident} IS NULL,NULL,{val})")
}

// The scheduler updates its own history after a check. Keep this machine-local
// state out of snapshots, and never replace it when restoring an older archive.
const BUSINESS_KV: &str =
    " WHERE LEFT(`key`,12) <> 'job_history:' AND `key` <> 'backup_history:v1'";

async fn digest_table(
    conn: &mut sqlx::MySqlConnection,
    query: &str,
    output: Option<&std::path::Path>,
) -> Result<(u64, String)> {
    let mut encoder = output
        .map(File::create)
        .transpose()
        .map_err(io)?
        .map(|file| flate2::write::GzEncoder::new(file, flate2::Compression::new(3)));
    let mut rows =
        sqlx::query_scalar::<_, sqlx::types::Json<Value>>(sqlx::AssertSqlSafe(query)).fetch(conn);
    let mut count = 0;
    let mut hasher = Sha256::new();
    while let Some(row) = rows.try_next().await? {
        let mut line = serde_json::to_vec(&row.0).map_err(io)?;
        line.push(b'\n');
        hasher.update(&line);
        if let Some(out) = &mut encoder {
            out.write_all(&line).map_err(io)?;
        }
        count += 1;
    }
    if let Some(out) = encoder {
        out.finish().map_err(io)?;
    }
    Ok((count, hex::encode(hasher.finalize())))
}

pub async fn snapshot(
    s: &AppState,
    tmp: &std::path::Path,
    prev: &Value,
    uploads: bool,
) -> Result<Option<(Value, String)>> {
    let id = format!(
        "{}_{}",
        Utc::now().format("%Y%m%d_%H%M%S"),
        crate::crypto::random_code(10)
    );
    let filename = format!("qingci_{id}.tar.gz");
    let mut meta = json!({});
    let mut changed = vec![];
    let mut tx = s.db.begin().await?;
    for (table, columns) in schema_on(&mut tx).await? {
        let path = tmp.join(format!("{table}.jsonl.gz"));
        let expr = columns
            .iter()
            .map(|(key, t)| column(key, t))
            .collect::<Vec<_>>()
            .join(",");
        let suffix = match table.as_str() {
            "ops_kv_state" => format!("{BUSINESS_KV} ORDER BY `key`"),
            "post_tags" => " ORDER BY post_id,tag_id".into(),
            _ if columns.contains_key("id") => " ORDER BY id".into(),
            _ => String::new(),
        };
        let query = format!("SELECT JSON_OBJECT({expr}) FROM `{table}`{suffix}");
        // Full exports need one scan. Incrementals only compress changed
        // tables, using the same read transaction for both passes.
        let baseline = prev["db_tables"][&table]["sha256"].as_str();
        let (count, sha) =
            digest_table(&mut tx, &query, baseline.is_none().then_some(&path)).await?;
        let dirty = baseline != Some(sha.as_str());
        if dirty && baseline.is_some() && digest_table(&mut tx, &query, Some(&path)).await?.1 != sha
        {
            return Err(bad("备份期间表内容发生变化，请稍后重试"));
        }
        meta[&table] = json!({"rows":count,"sha256":sha,"changed":dirty});
        if dirty {
            changed.push((table, path))
        }
    }
    tx.commit().await?;
    let old = prev["files"].clone();
    let root = s.config.upload_dir.clone();
    let target = tmp.join(&filename);
    let parent = prev["backup_id"].clone();
    let base = if prev["mode"] == "full" {
        parent.clone()
    } else {
        prev["base_backup_id"].clone()
    };
    let tables_same = keys(&meta) == keys(&prev["db_tables"]) && changed.is_empty();
    tokio::task::spawn_blocking(move || -> Result<_> {
        let files = if uploads {
            uploads::ensure_ready(&root)?;
            parse(&scan_uploads_dir_core(&root, &old.to_string()).map_err(io)?)?
        } else {
            json!({})
        };
        let dirty: Vec<_> = keys(&files)
            .into_iter()
            .filter(|n| old[n]["sha256"] != files[n]["sha256"])
            .collect();
        let deleted: Vec<_> = keys(&old)
            .into_iter()
            .filter(|n| uploads && files.get(n).is_none())
            .collect();
        if !parent.is_null() && tables_same && dirty.is_empty() && deleted.is_empty() {
            return Ok(None);
        }
        let m = json!({
            "format_version":1, "backup_id":id,
            "mode":if parent.is_null() {"full"} else {"incremental"},
            "base_backup_id":base, "parent_backup_id":parent,
            "created_at":Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string(),
            "app_version":env!("CARGO_PKG_VERSION"), "alembic_revision":crate::schema::VERSION,
            "include_uploads":uploads, "db_tables":meta, "files":files,
            "files_changed":dirty, "files_deleted":deleted
        });
        create_archive_core(&target, m.to_string().as_bytes(), &changed, &root, &dirty)
            .map_err(io)?;
        Ok(Some((m, filename)))
    })
    .await
    .map_err(io)?
}
fn binary(v: &Value) -> Result<Vec<u8>> {
    if v["__t__"] != "bytes" {
        return Err(bad("备份中的二进制字段无效"));
    }
    STANDARD
        .decode(v["v"].as_str().unwrap_or_default())
        .map_err(io)
}
fn decoded(v: &Value) -> &Value {
    if v.get("__t__").is_some() {
        &v["v"]
    } else {
        v
    }
}
fn check_token(v: &Value) -> Result<()> {
    let token = if v.is_object() {
        String::from_utf8(binary(v)?).map_err(io)?
    } else {
        v.as_str().unwrap_or_default().to_owned()
    };
    crate::secrets::decrypt(&token).map_err(|_| {
        bad("备份密钥与本站 FERNET_KEY 不匹配。请导入旧密钥或选择保留当前安全设置。")
    })?;
    Ok(())
}
fn preflight(rows: &HashMap<String, String>, preserve: bool) -> Result<Vec<i64>> {
    let mut users = vec![];
    for (t, file) in rows {
        if !SECURITY.contains(&t.as_str()) {
            continue;
        }
        for line in BufReader::new(File::open(file).map_err(io)?).lines() {
            let row = parse(&line.map_err(io)?)?;
            if t == "users" {
                users.push(row["id"].as_i64().ok_or_else(|| bad("备份账号无效"))?)
            }
            if preserve {
                continue;
            }
            if t == "totp_secrets"
                && (row["secret_encrypted"].is_null() || row["secret_encrypted"] == "")
            {
                return Err(bad("缺少 TOTP 密钥"));
            }
            for (k, v) in row.as_object().ok_or_else(|| bad("无效行"))? {
                if k.ends_with("_encrypted") && !v.is_null() && v != "" {
                    check_token(v)?
                }
            }
            if t == "ops_kv_state" {
                let cfg: Value =
                    serde_json::from_str(row["value_json"].as_str().unwrap_or_default())
                        .unwrap_or_default();
                if cfg["ai_api_key_encrypted"]
                    .as_str()
                    .is_some_and(|x| !x.is_empty())
                {
                    check_token(&cfg["ai_api_key_encrypted"])?
                }
            }
        }
    }
    Ok(users)
}
// Discard on early return or cancellation, even before sqlx can roll back.
struct RestoreConnection {
    connection: sqlx::pool::PoolConnection<MySql>,
    checks_disabled: bool,
}
impl Drop for RestoreConnection {
    fn drop(&mut self) {
        if self.checks_disabled {
            self.connection.close_on_drop();
        }
    }
}
async fn restore_db(
    s: &AppState,
    mut rows: HashMap<String, String>,
    schema: Schema,
    preserve: bool,
    files: &mut Option<uploads::Replacement>,
) -> Result<(usize, usize)> {
    let users = preflight(&rows, preserve)?;
    // Never return a connection with disabled FK checks to the pool, even on cancellation.
    let mut conn = RestoreConnection {
        connection: s.db.acquire().await?,
        checks_disabled: false,
    };
    let mut db = conn.connection.begin().await?;
    if rows.contains_key("users") && users.len() != 1 {
        return Err(bad("备份必须包含一个管理员"));
    }
    if preserve {
        let ids = sqlx::query_scalar::<_, i64>("SELECT id FROM users FOR UPDATE")
            .fetch_all(&mut *db)
            .await?;
        if users.len() != 1 || ids != users {
            return Err(bad("备份与本站的账号 ID 不一致，无法保留本站账号"));
        }
        rows.retain(|t, _| !SECURITY.contains(&t.as_str()))
    }
    // Never attach a newer discussion to an unrelated article with a reused ID.
    if rows.contains_key("posts")
        && !rows.contains_key("post_comments")
        && sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM post_comments")
            .fetch_one(&mut *db)
            .await?
            > 0
    {
        return Err(bad(
            "此备份不含留言表，当前站点已有留言。请在空库恢复旧版备份，避免留言与文章错配。",
        ));
    }
    // A pre-link-center snapshot can reuse IDs. Never attach newer links to old rows.
    for (parent, child, clear) in [
        ("posts", "post_aliases", "DELETE FROM post_aliases"),
        (
            "platform_short_links",
            "link_stats",
            "DELETE FROM link_stats",
        ),
    ] {
        if rows.contains_key(parent) && !rows.contains_key(child) {
            sqlx::query(clear).execute(&mut *db).await?;
        }
    }
    conn.checks_disabled = true;
    sqlx::query("SET FOREIGN_KEY_CHECKS=0")
        .execute(&mut *db)
        .await?;
    let mut total = 0;
    for (t, path) in &rows {
        let scope = if t == "ops_kv_state" { BUSINESS_KV } else { "" };
        sqlx::query(sqlx::AssertSqlSafe(format!("DELETE FROM `{t}`{scope}")))
            .execute(&mut *db)
            .await?;
        for line in BufReader::new(File::open(path).map_err(io)?).lines() {
            let row = parse(&line.map_err(io)?)?;
            if t == "ops_kv_state"
                && row["key"]
                    .as_str()
                    .is_some_and(|k| k.starts_with("job_history:") || k == "backup_history:v1")
            {
                continue;
            }
            let cols = schema[t]
                .iter()
                .filter(|(c, _)| row.get(*c).is_some())
                .collect::<Vec<_>>();
            if cols.is_empty() {
                return Err(bad("无法识别备份字段"));
            }
            let mut q = QueryBuilder::<MySql>::new(format!("INSERT INTO `{t}` ("));
            q.push(
                cols.iter()
                    .map(|(key, _)| format!("`{key}`"))
                    .collect::<Vec<_>>()
                    .join(","),
            )
            .push(") VALUES(");
            let mut sep = q.separated(",");
            for (k, kind) in cols {
                let v = &row[k];
                if v.is_null() {
                    sep.push("NULL");
                } else if is_binary(kind) {
                    sep.push_bind(binary(v)?);
                } else if kind == "json" && !v.is_string() {
                    sep.push_bind(v.to_string());
                } else if let Some(val) = decoded(v).as_str() {
                    sep.push_bind(val);
                } else if let Some(val) = v.as_bool() {
                    sep.push_bind(val);
                } else if v.is_number() {
                    sep.push_bind(v.to_string());
                } else {
                    return Err(bad("备份行格式无效"));
                }
            }
            q.push(")");
            q.build().execute(&mut *db).await?;
            total += 1;
        }
    }
    sqlx::query("SET FOREIGN_KEY_CHECKS=1")
        .execute(&mut *db)
        .await?;
    conn.checks_disabled = false;
    if let Some(files) = files {
        files.apply()?;
    }
    db.commit().await?;
    Ok((rows.len(), total))
}
pub async fn restore(
    s: &AppState,
    archives: Vec<PathBuf>,
    m: Value,
    opts: &Value,
) -> Result<Value> {
    let db = opts["restore_db"] != false;
    let files = opts["restore_uploads"] != false;
    let preserve = opts["preserve_security"] == true;
    if !db && !files {
        return Err(bad("请选择恢复内容"));
    }
    if m["format_version"] != 1 {
        return Err(bad("不支持此备份格式"));
    }
    let schema = if db { schema(s).await? } else { Schema::new() };
    let names = schema.keys().cloned().collect::<Vec<_>>();
    let root = s.config.upload_dir.clone();
    let count = archives.len();
    let (rows, mut replacement) = tokio::task::spawn_blocking(move || -> Result<_> {
        let rows = if db {
            stage_tables_core(&archives, &m["db_tables"].to_string(), &names).map_err(bad)?
        } else {
            HashMap::new()
        };
        let replacement = if files {
            Some(uploads::Replacement::stage(
                root,
                &archives,
                &m.to_string(),
            )?)
        } else {
            None
        };
        Ok((rows, replacement))
    })
    .await
    .map_err(io)??;
    let certs = rows.contains_key("ssl_certificates") && !preserve;
    let (tables, n) = if db {
        restore_db(s, rows, schema, preserve, &mut replacement).await?
    } else {
        if let Some(files) = &mut replacement {
            files.apply()?;
        }
        (0, 0)
    };
    // No await between the database commit and accepting the corresponding
    // files. Dropping an unaccepted replacement rolls the files back.
    let (added, removed) = if let Some(files) = replacement {
        files.accept()
    } else {
        (0, 0)
    };
    s.startup.invalidate();
    if db {
        crate::operations::load_protection(s).await;
    }
    let restored_certs = if certs {
        crate::operations::refresh_certs(s).await.map_err(|e| {
            tracing::error!("备份恢复后证书部署失败 {e:?}");
            ApiError::conflict("数据已恢复，证书部署失败。请在证书管理中重新部署。")
        })?
    } else {
        0
    };
    Ok(
        json!({"chain_length":count,"restored_db":db,"restored_uploads":files,"restored_tables":tables,"restored_rows":n,"restored_files":added,"removed_files":removed,"restored_certs":restored_certs}),
    )
}

/// Check the exact recovery point in a private temporary directory. No
/// database writes or staging inside the live uploads mount are needed.
pub(super) fn verify(paths: &[PathBuf], target: &Value, root: &std::path::Path) -> Result<Value> {
    let names = keys(&target["db_tables"]).into_iter().collect::<Vec<_>>();
    if names.iter().any(|n| !ident(n) || n.len() > 64) {
        return Err(bad("备份表名无效"));
    }
    for path in paths {
        // tar can stop before EOF. Read the gzip trailer too, even in a base
        // archive whose last entries have been superseded by a newer one.
        let mut data = flate2::read::GzDecoder::new(File::open(path).map_err(io)?);
        std::io::copy(&mut data, &mut std::io::sink()).map_err(|_| bad("备份压缩包损坏"))?;
    }
    let rows = stage_tables_core(paths, &target["db_tables"].to_string(), &names).map_err(bad)?;
    let credentials_readable = preflight(&rows, false).is_ok();
    let files = if target["include_uploads"] == true {
        stage_uploads_core(paths, &target.to_string(), &root.join("staged"), root)
            .map_err(bad)?
            .len()
    } else {
        0
    };
    Ok(
        json!({"chain_length":paths.len(),"tables":rows.len(),"files":files,"credentials_readable":credentials_readable}),
    )
}
