//! Certificate HTTP endpoints. Account credentials, ACME challenges, PEM
//! deployment and CLI bootstrap each own their validation and IO.
mod accounts;
mod bootstrap;
mod catalog;
mod issuance;
mod material;

use super::*;
use accounts::{accounts, CA, DNS};
pub use bootstrap::bootstrap_tls;
pub(super) use catalog::status_summary;
use catalog::{list, one, summary};
pub(super) use issuance::renew;
use issuance::{issue, start_issue};
pub use material::refresh_certs;
use material::{deploy, download, snippet, upload};
use openssl::{pkey::PKey, x509::X509};
use qingci_accel::acme;

pub(super) fn router() -> Router<Shared> {
    Router::new()
        .route("/ssl/overview", get(overview))
        .merge(accounts::router())
        .route("/ssl/certificates", get(certificates).post(create))
        .route("/ssl/certificates/upload", post(upload))
        .route("/ssl/certificates/{id}", put(edit).delete(delete))
        .route("/ssl/certificates/{id}/issue", post(issue))
        .route("/ssl/certificates/{id}/deploy", post(deploy))
        .route("/ssl/certificates/{id}/download", get(download))
        .route("/ssl/certificates/{id}/nginx-snippet", get(snippet))
}
fn cert_domains(v: &Value, strict: bool) -> Result<Vec<String>, ApiError> {
    let mut out = vec![];
    for item in v.as_array().ok_or_else(|| bad("域名必须是列表"))? {
        let text = val(item).trim_end_matches('.').to_ascii_lowercase();
        let host = text.strip_prefix("*.").unwrap_or(&text);
        if !crate::edge::valid_domain(host) || strict && !host.contains('.') {
            return Err(bad("域名格式无效"));
        }
        if !out.contains(&text) {
            out.push(text)
        }
    }
    if out.is_empty() || strict && out.len() > 20 {
        return Err(bad("请设置有效的域名列表，ACME 最多 20 个域名"));
    }
    Ok(out)
}
fn subdir(value: &str, primary: &str) -> Result<String, ApiError> {
    let mut name = value.trim().to_owned();
    if name.is_empty() {
        name = primary
            .replace("*.", "wildcard.")
            .chars()
            .take(120)
            .collect()
    }
    if name.is_empty()
        || name.len() > 128
        || name.starts_with('.')
        || name.contains("..")
        || !name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
    {
        return Err(bad("证书部署子目录不合法"));
    }
    Ok(name)
}
fn pair(full: &str, key: &str) -> Result<acme::CertInfo, ApiError> {
    if full.contains("PRIVATE KEY") {
        return Err(bad("证书链中不能包含私钥"));
    }
    let cert = X509::from_pem(full.as_bytes())
        .and_then(|x| x.public_key())
        .map_err(|_| bad("无法读取证书公钥"))?;
    if key.contains("ENCRYPTED") {
        return Err(bad("不支持加密私钥"));
    }
    let private = PKey::private_key_from_pem_passphrase(key.as_bytes(), b"")
        .map_err(|_| bad("无法读取私钥"))?;
    if !cert.public_eq(&private) {
        return Err(bad("证书与私钥不匹配"));
    }
    acme::cert_parse_pem_core(full).map_err(bad)
}
fn parse_time(text: &str) -> Result<NaiveDateTime, ApiError> {
    chrono::DateTime::parse_from_rfc3339(text)
        .map(|d| d.naive_utc())
        .map_err(|_| bad("证书日期无效"))
}
async fn certificates(_: AuthUser, State(s): State<Shared>) -> ResultJson {
    Ok(ok(list(&s).await?))
}
async fn overview(_: AuthUser, State(s): State<Shared>) -> ResultJson {
    let (items, dns, accounts) =
        tokio::try_join!(list(&s), accounts(&s, true), accounts(&s, false))?;
    Ok(ok(
        json!({"summary":summary(&items),"cert_dir":s.config.cert_dir,"reload_hook_configured":!s.config.cert_reload_cmd.is_empty(),"dns_providers":*DNS,"acme_providers":*CA,"certificates":items,"dns_accounts":dns,"acme_accounts":accounts}),
    ))
}

async fn create(
    u: AuthUser,
    State(s): State<Shared>,
    client: Client,
    Json(v): Json<Value>,
) -> ResultJson {
    let immediately = boolean(&v["issue_immediately"]);
    let id = save(&s, None, v).await?;
    audit(
        &s,
        "ssl",
        "cert_create",
        &u.username,
        &client.ip,
        &id.to_string(),
        "",
    )
    .await;
    if immediately {
        start_issue(s.clone(), id, json!({})).await?;
    }
    Ok(ok(one(&s, id).await?))
}
async fn edit(
    u: AuthUser,
    State(s): State<Shared>,
    client: Client,
    Path(id): Path<i64>,
    Json(v): Json<Value>,
) -> ResultJson {
    save(&s, Some(id), v).await?;
    audit(
        &s,
        "ssl",
        "cert_update",
        &u.username,
        &client.ip,
        &id.to_string(),
        "",
    )
    .await;
    Ok(ok(one(&s, id).await?))
}
async fn save(s: &AppState, id: Option<i64>, input: Value) -> Result<i64, ApiError> {
    let _guard = crate::edge::LOCK.lock().await;
    let mut v = if let Some(id) = id {
        one(s, id).await?
    } else {
        json!({"source":"acme","auto_renew":true,"auto_deploy":true,"trigger_reload":true,"renew_before_days":30,"key_type":"ec256"})
    };
    if v["status"] == "issuing" {
        return Err(ApiError::conflict("证书正在签发"));
    }
    if v["source"] == "manual" && input["source"] == "acme" {
        v["auto_renew"] = json!(true);
        v["key_type"] = json!("ec256")
    }
    update_fields(
        &mut v,
        &input,
        &[
            "name",
            "source",
            "domains",
            "key_type",
            "auto_renew",
            "auto_deploy",
            "renew_before_days",
            "trigger_reload",
            "dns_account_id",
            "acme_account_id",
            "deploy_subdir",
        ],
    );
    let name = required(&v["name"], 120)?;
    let acme = v["source"] == "acme";
    if !acme && (id.is_none() || v["source"] != "manual") {
        return Err(bad("手动证书请先上传"));
    }
    if acme
        && (!matches!(val(&v["key_type"]), "ec256" | "ec384")
            || num(&v["dns_account_id"]) < 1
            || num(&v["acme_account_id"]) < 1)
    {
        return Err(bad("请为自动续签选择密钥类型、DNS 和 ACME 账户"));
    }
    let domains = cert_domains(&v["domains"], acme)?;
    let dir = subdir(val(&v["deploy_subdir"]), &domains[0])?;
    let days = range(&v["renew_before_days"], 1, 89)?;
    let stmt = if id.is_some() {
        "UPDATE ssl_certificates SET name=?,primary_domain=?,domains_json=?,source=?,key_type=?,dns_account_id=?,acme_account_id=?,auto_renew=?,renew_before_days=?,auto_deploy=?,deploy_subdir=?,trigger_reload=?,updated_at=UTC_TIMESTAMP() WHERE id=?"
    } else {
        "INSERT INTO ssl_certificates(name,primary_domain,domains_json,source,key_type,dns_account_id,acme_account_id,auto_renew,renew_before_days,auto_deploy,deploy_subdir,trigger_reload,created_at,updated_at) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,UTC_TIMESTAMP(),UTC_TIMESTAMP())"
    };
    let mut q = sqlx::query(stmt)
        .bind(name)
        .bind(&domains[0])
        .bind(json!(domains).to_string())
        .bind(val(&v["source"]))
        .bind(val(&v["key_type"]))
        .bind(v["dns_account_id"].as_i64())
        .bind(v["acme_account_id"].as_i64())
        .bind(acme && boolean(&v["auto_renew"]))
        .bind(days)
        .bind(boolean(&v["auto_deploy"]))
        .bind(dir)
        .bind(boolean(&v["trigger_reload"]));
    if let Some(id) = id {
        q = q.bind(id)
    }
    let result = q.execute(&s.db).await?;
    Ok(id.unwrap_or(result.last_insert_id() as i64))
}
async fn delete(
    u: AuthUser,
    State(s): State<Shared>,
    client: Client,
    Path(id): Path<i64>,
) -> ResultJson {
    let _guard = crate::edge::LOCK.lock().await;
    if sqlx::query("DELETE FROM ssl_certificates WHERE id=? AND status<>'issuing'")
        .bind(id)
        .execute(&s.db)
        .await?
        .rows_affected()
        == 0
    {
        return Err(missing());
    }
    audit(
        &s,
        "ssl",
        "cert_delete",
        &u.username,
        &client.ip,
        &id.to_string(),
        "删除证书记录",
    )
    .await;
    Ok(ok(json!({"deleted_id":id})))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn validate_domain_and_directory() {
        assert_eq!(
            cert_domains(
                &json!(["*.Example.test", "example.test", "example.test"]),
                true
            )
            .unwrap(),
            ["*.example.test", "example.test"]
        );
        assert!(cert_domains(&json!(["*.bad*.test"]), true).is_err());
        assert!(subdir("../etc", "foo.test").is_err());
        assert!(subdir(".runtime.env", "foo.test").is_err());
        assert_eq!(subdir("", "*.foo.test").unwrap(), "wildcard.foo.test");
    }
}
