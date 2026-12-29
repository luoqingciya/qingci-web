use super::*;
use axum::{
    http::header,
    response::{IntoResponse, Response},
};
pub(super) async fn insert_upload(
    conn: &mut sqlx::MySqlConnection,
    v: &Value,
) -> Result<i64, ApiError> {
    let name = required(&v["name"], 120)?;
    let chain = val(&v["fullchain_pem"]);
    let key = val(&v["privkey_pem"]);
    let info = pair(chain, key)?;
    let names = cert_domains(&json!(info.domains), false)?;
    let dir = subdir(val(&v["deploy_subdir"]), &names[0])?;
    let auto = v["auto_deploy"].as_bool().unwrap_or(true);
    let trigger = v["trigger_reload"].as_bool().unwrap_or(true);
    let issuer = if info.issuer_org.is_empty() {
        info.issuer_cn
    } else {
        info.issuer_org
    };
    let expires = parse_time(&info.not_after)?;
    let status = if expires > Utc::now().naive_utc() {
        "active"
    } else {
        "expired"
    };
    let id=sqlx::query("INSERT INTO ssl_certificates(name,primary_domain,domains_json,source,key_type,status,auto_renew,auto_deploy,deploy_subdir,trigger_reload,issuer,serial_number,fingerprint_sha256,not_before,not_after,fullchain_pem,privkey_encrypted,last_issued_at,last_log,created_at,updated_at) VALUES(?,?,?,'manual',?,?,0,?,?,?,?,?,?,?,?,?,?,UTC_TIMESTAMP(),?,UTC_TIMESTAMP(),UTC_TIMESTAMP())")
 .bind(name).bind(&names[0]).bind(json!(names).to_string()).bind(info.key_algorithm.chars().take(16).collect::<String>()).bind(status).bind(auto).bind(dir).bind(trigger).bind(issuer).bind(info.serial_hex).bind(info.fingerprint_sha256).bind(parse_time(&info.not_before)?).bind(expires).bind(format!("{chain}\n")).bind(encrypt(&format!("{key}\n"))?).bind(format!("手动上传证书，共 {} 个域名",names.len())).execute(conn).await?.last_insert_id() as i64;

    Ok(id)
}
pub(super) async fn upload(
    u: AuthUser,
    State(s): State<Shared>,
    client: Client,
    Json(v): Json<Value>,
) -> ResultJson {
    let id = insert_upload(&mut *s.db.acquire().await?, &v).await?;
    let name = val(&v["name"]);
    let auto = v["auto_deploy"].as_bool().unwrap_or(true);
    audit(
        &s,
        "ssl",
        "cert_upload",
        &u.username,
        &client.ip,
        &id.to_string(),
        name,
    )
    .await;
    if auto {
        deploy_row(&s, id).await?;
    }
    Ok(ok(one(&s, id).await?))
}
/// Both individual deployment and post-restore refresh must validate the same
/// directory, certificate/key pair and file modes before handing off to Nginx.
fn deployment_files(s: &AppState, r: &MySqlRow) -> Result<nginx::Files, ApiError> {
    let dir = s.config.cert_dir.join(subdir(
        r.try_get("deploy_subdir")?,
        r.try_get("primary_domain")?,
    )?);
    let chain: String = r
        .try_get::<Option<String>, _>("fullchain_pem")?
        .ok_or_else(|| bad("尚未签发证书"))?;
    let key = decrypt(
        &r.try_get::<Option<String>, _>("privkey_encrypted")?
            .ok_or_else(|| bad("缺少私钥"))?,
    )?;
    pair(&chain, &key)?;
    Ok(vec![
        (dir.join("fullchain.pem"), chain.into_bytes(), 0o644),
        (dir.join("privkey.pem"), key.into_bytes(), 0o600),
    ])
}

pub(super) async fn deploy_row(s: &AppState, id: i64) -> Result<String, ApiError> {
    let _guard = nginx::LOCK.lock().await;
    let mut tx = s.db.begin().await?;
    let r=sqlx::query("SELECT deploy_subdir,primary_domain,fullchain_pem,privkey_encrypted,trigger_reload FROM ssl_certificates WHERE id=? FOR UPDATE").bind(id).fetch_optional(&mut *tx).await?.ok_or_else(missing)?;
    let files = deployment_files(s, &r)?;
    sqlx::query("UPDATE ssl_certificates SET last_deployed_at=UTC_TIMESTAMP(),updated_at=UTC_TIMESTAMP(),last_log=RIGHT(CONCAT(COALESCE(last_log,''),'\\n证书部署 ',UTC_TIMESTAMP()),16000) WHERE id=?").bind(id).execute(&mut *tx).await?;
    nginx::apply(s, tx, files, r.try_get("trigger_reload")?).await
}
pub(super) async fn deploy(
    u: AuthUser,
    State(s): State<Shared>,
    client: Client,
    Path(id): Path<i64>,
) -> ResultJson {
    let msg = deploy_row(&s, id).await?;
    let v = one(&s, id).await?;
    audit(
        &s,
        "ssl",
        "cert_deploy",
        &u.username,
        &client.ip,
        &id.to_string(),
        &msg,
    )
    .await;
    Ok(ok(
        json!({"deploy_path":v["deploy_path"],"certificate":v,"message":msg}),
    ))
}
#[derive(Deserialize)]
pub(super) struct Download {
    part: Option<String>,
}
pub(super) async fn download(
    u: AuthUser,
    State(s): State<Shared>,
    client: Client,
    Path(id): Path<i64>,
    Query(q): Query<Download>,
) -> Result<Response, ApiError> {
    let part = q.part.as_deref().unwrap_or("fullchain");
    let v = sqlx::query("SELECT fullchain_pem,privkey_encrypted FROM ssl_certificates WHERE id=?")
        .bind(id)
        .fetch_optional(&s.db)
        .await?
        .ok_or_else(missing)?;
    let content = match part {
        "fullchain" => v
            .try_get::<Option<String>, _>("fullchain_pem")?
            .ok_or_else(missing)?,
        "privkey" => decrypt(
            &v.try_get::<Option<String>, _>("privkey_encrypted")?
                .ok_or_else(missing)?,
        )?,
        _ => return Err(bad("无效的下载类型")),
    };
    audit(
        &s,
        "ssl",
        "cert_download",
        &u.username,
        &client.ip,
        &id.to_string(),
        part,
    )
    .await;
    Ok((
        [
            (header::CONTENT_TYPE, "application/x-pem-file".to_owned()),
            (header::CACHE_CONTROL, "private, no-store".into()),
            (
                header::CONTENT_DISPOSITION,
                format!("attachment; filename=\"{part}.pem\""),
            ),
        ],
        content,
    )
        .into_response())
}
pub(super) async fn snippet(
    _: AuthUser,
    State(s): State<Shared>,
    Path(id): Path<i64>,
) -> ResultJson {
    let v = one(&s, id).await?;
    let dir = subdir(val(&v["deploy_subdir"]), val(&v["primary_domain"]))?;
    let names = cert_domains(&v["domains"], false)?.join(" ");
    let chain = format!("/etc/nginx/certs/{dir}/fullchain.pem");
    let key = format!("/etc/nginx/certs/{dir}/privkey.pem");
    let text=format!("server {{\n    listen 443 ssl;\n    listen [::]:443 ssl;\n    http2 on;\n    server_name {names};\n    ssl_certificate {chain};\n    ssl_certificate_key {key};\n    ssl_protocols TLSv1.2 TLSv1.3;\n}}");
    Ok(ok(
        json!({"subdir":dir,"host_deploy_path":v["deploy_path"],"nginx_cert_path":chain,"nginx_key_path":key,"snippet":text}),
    ))
}
/// Restore valid PEM pairs after importing a database. Validate and decrypt all
/// inputs before touching any active key or reloading the reverse proxy.
pub async fn refresh_certs(s: &AppState) -> Result<usize, ApiError> {
    let _guard = nginx::LOCK.lock().await;
    let mut tx = s.db.begin().await?;
    let rows=sqlx::query("SELECT id,deploy_subdir,primary_domain,fullchain_pem,privkey_encrypted FROM ssl_certificates WHERE fullchain_pem IS NOT NULL AND privkey_encrypted IS NOT NULL AND (not_after IS NULL OR not_after>UTC_TIMESTAMP()) ORDER BY id FOR UPDATE").fetch_all(&mut *tx).await?;
    let mut files = Vec::new();
    for row in &rows {
        files.extend(deployment_files(s, row)?);
        sqlx::query("UPDATE ssl_certificates SET last_deployed_at=UTC_TIMESTAMP() WHERE id=?")
            .bind(row.try_get::<i64, _>("id")?)
            .execute(&mut *tx)
            .await?;
    }
    if !files.is_empty() {
        nginx::apply(s, tx, files, true).await?;
    }
    Ok(rows.len())
}
