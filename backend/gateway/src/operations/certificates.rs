use super::*;
use axum::{
    http::header,
    response::{IntoResponse, Response},
};
use openssl::{pkey::PKey, x509::X509};
use qingci_accel::{acme, dns_providers};

pub(super) fn router() -> Router<Shared> {
    Router::new()
        .route("/ssl/overview", get(overview))
        .route("/ssl/dns-accounts", get(dns_accounts).post(add_dns))
        .route("/ssl/dns-accounts/{id}", put(edit_dns).delete(delete_dns))
        .route("/ssl/dns-accounts/{id}/verify", post(verify_dns))
        .route("/ssl/acme-accounts", get(acme_accounts).post(add_acme))
        .route(
            "/ssl/acme-accounts/{id}",
            put(edit_acme).delete(delete_acme),
        )
        .route("/ssl/certificates", get(certificates).post(create))
        .route("/ssl/certificates/upload", post(upload))
        .route("/ssl/certificates/{id}", put(edit).delete(delete))
        .route("/ssl/certificates/{id}/issue", post(issue))
        .route("/ssl/certificates/{id}/deploy", post(deploy))
        .route("/ssl/certificates/{id}/download", get(download))
        .route("/ssl/certificates/{id}/nginx-snippet", get(snippet))
}
static DNS: LazyLock<Vec<Value>> =
    LazyLock::new(|| serde_json::from_str(include_str!("dns_providers.json")).unwrap());
static CA: LazyLock<Vec<Value>> =
    LazyLock::new(|| serde_json::from_str(include_str!("acme_providers.json")).unwrap());
fn provider<'a>(providers: &'a [Value], name: &str) -> Result<&'a Value, ApiError> {
    providers
        .iter()
        .find(|item| item["code"] == name)
        .ok_or_else(|| bad("不支持的服务商"))
}
fn credentials(encrypted: &Value) -> ResultValue {
    serde_json::from_str(&decrypt(val(encrypted))?).map_err(|_| fail("DNS 凭据格式无效"))
}
fn dns_view(mut v: Value) -> ResultValue {
    let meta = provider(&DNS, val(&v["provider"]))?;
    let creds = credentials(&v["credentials_encrypted"]).unwrap_or_default();
    let mut public = json!({});
    let mut masked = json!({});
    let mut configured = vec![];
    for field in meta["fields"].as_array().unwrap() {
        let k = val(&field["key"]);
        let x = val(&creds[k]);
        if boolean(&field["secret"]) {
            if !x.is_empty() {
                configured.push(k);
                masked[k] = json!("****")
            }
        } else {
            public[k] = json!(x)
        }
    }
    v.as_object_mut().unwrap().remove("credentials_encrypted");
    v["provider_label"] = meta["label"].clone();
    v["public_fields"] = public;
    v["configured_secret_fields"] = json!(configured);
    v["masked_secrets"] = masked;
    Ok(v)
}
async fn accounts(s: &AppState, dns: bool) -> Result<Vec<Value>, ApiError> {
    let stmt = if dns {
        "SELECT d.id,d.name,d.provider,d.credentials_encrypted,d.remark,d.last_verified_at,d.last_verify_error,d.created_at,d.updated_at,(SELECT COUNT(*) FROM ssl_certificates WHERE dns_account_id=d.id) ref_count FROM ssl_dns_accounts d ORDER BY d.id DESC"
    } else {
        "SELECT a.id,a.name,a.ca_provider,a.email,a.directory_url,a.account_url,a.eab_kid,a.created_at,a.updated_at,IF(a.account_key_encrypted IS NULL,0,1) has_account_key,IF(a.eab_hmac_encrypted IS NULL,0,1) has_eab_hmac,(SELECT COUNT(*) FROM ssl_certificates WHERE acme_account_id=a.id) ref_count FROM ssl_acme_accounts a ORDER BY a.id DESC"
    };
    sqlx::query(stmt)
        .fetch_all(&s.db)
        .await?
        .iter()
        .map(|r| {
            let mut v = row_json(r)?;
            if dns {
                return dns_view(v);
            }
            v["ca_label"] = provider(&CA, val(&v["ca_provider"]))?["label"].clone();
            for k in ["has_account_key", "has_eab_hmac"] {
                v[k] = json!(num(&v[k]) == 1 || boolean(&v[k]))
            }
            Ok(v)
        })
        .collect()
}
async fn dns_accounts(_: AuthUser, State(s): State<Shared>) -> ResultJson {
    Ok(ok(accounts(&s, true).await?))
}
async fn acme_accounts(_: AuthUser, State(s): State<Shared>) -> ResultJson {
    Ok(ok(accounts(&s, false).await?))
}
fn normalized_credentials(meta: &Value, old: &Value, incoming: &Value) -> ResultValue {
    let mut data = json!({});
    for field in meta["fields"].as_array().unwrap() {
        let key = val(&field["key"]);
        let mut x = val(&incoming[key]);
        if incoming[key].is_null() || x.is_empty() && boolean(&field["secret"]) {
            x = if old[key].is_null() {
                val(&field["default"])
            } else {
                val(&old[key])
            };
        }
        if boolean(&field["required"]) && x.is_empty() {
            return Err(bad(format!("缺少 {}", val(&field["label"]))));
        }
        if !x.is_empty() {
            data[key] = json!(x)
        }
    }
    if meta["code"] == "webhook" {
        validate_url(val(&data["endpoint_url"]))?;
        let n = val(&data["timeout_secs"])
            .parse::<u64>()
            .map_err(|_| bad("Webhook 超时应为整数"))?;
        data["timeout_secs"] = json!(n.clamp(5, 120).to_string());
    }
    Ok(data)
}
async fn add_dns(
    u: AuthUser,
    State(s): State<Shared>,
    client: Client,
    Json(input): Json<Value>,
) -> ResultJson {
    save_account(&s, &u.username, &client.ip, true, None, input).await
}
async fn edit_dns(
    u: AuthUser,
    State(s): State<Shared>,
    client: Client,
    Path(id): Path<i64>,
    Json(input): Json<Value>,
) -> ResultJson {
    save_account(&s, &u.username, &client.ip, true, Some(id), input).await
}
async fn add_acme(
    u: AuthUser,
    State(s): State<Shared>,
    client: Client,
    Json(input): Json<Value>,
) -> ResultJson {
    save_account(&s, &u.username, &client.ip, false, None, input).await
}
async fn edit_acme(
    u: AuthUser,
    State(s): State<Shared>,
    client: Client,
    Path(id): Path<i64>,
    Json(input): Json<Value>,
) -> ResultJson {
    save_account(&s, &u.username, &client.ip, false, Some(id), input).await
}
async fn save_account(
    s: &AppState,
    user: &str,
    ip: &str,
    dns: bool,
    id: Option<i64>,
    input: Value,
) -> ResultJson {
    let mut tx = s.db.begin().await?;
    let mut data = if let Some(id) = id {
        let stmt = if dns {
            "SELECT * FROM ssl_dns_accounts WHERE id=? FOR UPDATE"
        } else {
            "SELECT * FROM ssl_acme_accounts WHERE id=? FOR UPDATE"
        };
        row_json(
            &sqlx::query(stmt)
                .bind(id)
                .fetch_optional(&mut *tx)
                .await?
                .ok_or_else(missing)?,
        )?
    } else {
        json!({"ca_provider":input["ca_provider"]})
    };
    let previous = data["provider"].clone();
    update_fields(
        &mut data,
        &input,
        &[
            "name",
            "provider",
            "remark",
            "email",
            "directory_url",
            "eab_kid",
        ],
    );
    let name = required(&data["name"], 80)?;
    let result = if dns {
        let kind = val(&data["provider"]);
        let meta = provider(&DNS, kind)?;
        let old = if id.is_some() && previous == kind {
            credentials(&data["credentials_encrypted"])?
        } else {
            Value::Null
        };
        let creds = normalized_credentials(meta, &old, &input["credentials"])?;
        let encrypted = encrypt(&creds.to_string())?;
        let stmt = if id.is_some() {
            "UPDATE ssl_dns_accounts SET name=?,provider=?,credentials_encrypted=?,remark=?,last_verified_at=NULL,last_verify_error=NULL,updated_at=UTC_TIMESTAMP() WHERE id=?"
        } else {
            "INSERT INTO ssl_dns_accounts(name,provider,credentials_encrypted,remark,created_at,updated_at) VALUES(?,?,?,?,UTC_TIMESTAMP(),UTC_TIMESTAMP())"
        };
        let mut q = sqlx::query(stmt)
            .bind(name)
            .bind(kind)
            .bind(encrypted)
            .bind(val(&data["remark"]));
        if let Some(id) = id {
            q = q.bind(id)
        }
        q.execute(&mut *tx).await?
    } else {
        let kind = val(&data["ca_provider"]);
        let meta = provider(&CA, kind)?;
        let mut url = val(&data["directory_url"]);
        if url.is_empty() {
            url = val(&meta["directory_url"])
        }
        validate_url(url)?;
        let eab = if val(&input["eab_hmac_key"]).is_empty() {
            data["eab_hmac_encrypted"].as_str().map(str::to_owned)
        } else {
            Some(encrypt(val(&input["eab_hmac_key"]))?)
        };
        let stmt = if id.is_some() {
            "UPDATE ssl_acme_accounts SET name=?,email=?,directory_url=?,eab_kid=?,eab_hmac_encrypted=?,updated_at=UTC_TIMESTAMP() WHERE id=?"
        } else {
            "INSERT INTO ssl_acme_accounts(name,email,directory_url,eab_kid,eab_hmac_encrypted,ca_provider,account_key_encrypted,created_at,updated_at) VALUES(?,?,?,?,?,?,?,UTC_TIMESTAMP(),UTC_TIMESTAMP())"
        };
        let mut q = sqlx::query(stmt)
            .bind(name)
            .bind(val(&data["email"]))
            .bind(url)
            .bind(data["eab_kid"].as_str().filter(|x| !x.is_empty()))
            .bind(eab);
        if let Some(id) = id {
            q = q.bind(id)
        } else {
            q = q.bind(kind).bind(encrypt(
                &acme::acme_generate_account_key_pem().map_err(fail)?,
            )?)
        }
        q.execute(&mut *tx).await?
    };
    tx.commit().await?;
    let id = id.unwrap_or(result.last_insert_id() as i64);
    audit(
        s,
        "ssl",
        if dns {
            "dns_account_save"
        } else {
            "acme_account_save"
        },
        user,
        ip,
        name,
        "",
    )
    .await;
    Ok(ok(accounts(s, dns)
        .await?
        .into_iter()
        .find(|v| v["id"] == id)
        .ok_or_else(missing)?))
}
async fn delete_dns(
    u: AuthUser,
    State(s): State<Shared>,
    client: Client,
    Path(id): Path<i64>,
) -> ResultJson {
    delete_account(&s, &u.username, &client.ip, true, id).await
}
async fn delete_acme(
    u: AuthUser,
    State(s): State<Shared>,
    client: Client,
    Path(id): Path<i64>,
) -> ResultJson {
    delete_account(&s, &u.username, &client.ip, false, id).await
}
async fn delete_account(s: &AppState, user: &str, ip: &str, dns: bool, id: i64) -> ResultJson {
    let stmt = if dns {
        "DELETE FROM ssl_dns_accounts WHERE id=? AND NOT EXISTS (SELECT 1 FROM ssl_certificates WHERE dns_account_id=?)"
    } else {
        "DELETE FROM ssl_acme_accounts WHERE id=? AND NOT EXISTS (SELECT 1 FROM ssl_certificates WHERE acme_account_id=?)"
    };
    if sqlx::query(stmt)
        .bind(id)
        .bind(id)
        .execute(&s.db)
        .await?
        .rows_affected()
        == 0
    {
        return Err(ApiError::conflict("账户不存在或仍被证书引用"));
    }
    audit(
        s,
        "ssl",
        if dns {
            "dns_account_delete"
        } else {
            "acme_account_delete"
        },
        user,
        ip,
        &id.to_string(),
        "",
    )
    .await;
    Ok(ok(json!({"deleted_id":id})))
}
async fn verify_dns(_: AuthUser, State(s): State<Shared>, Path(id): Path<i64>) -> ResultJson {
    let (provider, encrypted): (String, String) =
        sqlx::query_as("SELECT provider,credentials_encrypted FROM ssl_dns_accounts WHERE id=?")
            .bind(id)
            .fetch_optional(&s.db)
            .await?
            .ok_or_else(missing)?;
    let creds = decrypt(&encrypted)?;
    let raw = tokio::task::spawn_blocking(move || {
        dns_providers::dns_verify_account_json(&provider, &creds)
    })
    .await
    .map_err(|_| fail("DNS 验证任务失败"))?
    .map_err(fail)?;
    let mut v: Value = serde_json::from_str(&raw).map_err(|_| fail("无法读取 DNS 验证结果"))?;
    let error = (!boolean(&v["ok"])).then_some("验证失败，请核对账户凭据、接口权限和网络");
    if let Some(text) = error {
        v["message"] = json!(text)
    }
    sqlx::query("UPDATE ssl_dns_accounts SET last_verified_at=UTC_TIMESTAMP(),last_verify_error=?,updated_at=UTC_TIMESTAMP() WHERE id=?").bind(error).bind(id).execute(&s.db).await?;
    v["verified_at"] = json!(Utc::now());
    Ok(ok(v))
}

fn cert_domains(v: &Value, strict: bool) -> Result<Vec<String>, ApiError> {
    let mut out = vec![];
    for item in v.as_array().ok_or_else(|| bad("域名必须是列表"))? {
        let text = val(item).trim_end_matches('.').to_ascii_lowercase();
        let host = text.strip_prefix("*.").unwrap_or(&text);
        if !nginx::valid_domain(host) || strict && !host.contains('.') {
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
pub(super) async fn list(s: &AppState) -> Result<Vec<Value>, ApiError> {
    let rows=sqlx::query("SELECT c.id,c.name,c.primary_domain,c.domains_json,c.source,c.key_type,c.status,c.dns_account_id,c.acme_account_id,c.auto_renew,c.renew_before_days,c.auto_deploy,c.deploy_subdir,c.trigger_reload,c.issuer,c.serial_number,c.fingerprint_sha256,c.not_before,c.not_after,c.last_issued_at,c.last_deployed_at,c.last_error,c.last_log,c.created_at,c.updated_at,IF(c.fullchain_pem IS NOT NULL AND c.privkey_encrypted IS NOT NULL,1,0) has_certificate,d.name dns_account_name,d.provider dns_provider,a.name acme_account_name FROM ssl_certificates c LEFT JOIN ssl_dns_accounts d ON d.id=c.dns_account_id LEFT JOIN ssl_acme_accounts a ON a.id=c.acme_account_id ORDER BY c.id DESC").fetch_all(&s.db).await?;
    let now = Utc::now().naive_utc();
    rows.iter()
        .map(|r| {
            let mut v = row_json(r)?;
            v["domains"] = serde_json::from_str(val(&v["domains_json"]))
                .unwrap_or_else(|_| json!([v["primary_domain"]]));
            v.as_object_mut().unwrap().remove("domains_json");
            v["deploy_path"] = json!(s
                .config
                .cert_dir
                .join(subdir(val(&v["deploy_subdir"]), val(&v["primary_domain"]))?));
            v["has_certificate"] =
                json!(num(&v["has_certificate"]) == 1 || boolean(&v["has_certificate"]));
            v["days_remaining"] = Value::Null;
            if let Some(expiry) = r.try_get::<Option<NaiveDateTime>, _>("not_after")? {
                let days = (expiry - now).num_seconds().div_euclid(86400);
                v["days_remaining"] = json!(days);
                if v["status"] != "issuing" {
                    v["status"] = json!(if expiry <= now {
                        "expired"
                    } else if days <= num(&v["renew_before_days"]) {
                        "expiring"
                    } else {
                        "active"
                    });
                }
            }
            Ok(v)
        })
        .collect()
}
pub(super) fn summary(items: &[Value]) -> Value {
    let mut v = json!({"total":items.len()});
    for (k, kind) in [
        ("active", "active"),
        ("expiring_soon", "expiring"),
        ("expired", "expired"),
        ("failed", "failed"),
        ("pending", "pending"),
    ] {
        v[k] = json!(items.iter().filter(|r| r["status"] == kind).count());
    }
    v
}
async fn one(s: &AppState, id: i64) -> ResultValue {
    list(s)
        .await?
        .into_iter()
        .find(|v| v["id"] == id)
        .ok_or_else(missing)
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
    let _guard = nginx::LOCK.lock().await;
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
    let _guard = nginx::LOCK.lock().await;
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
async fn insert_upload(conn: &mut sqlx::MySqlConnection, v: &Value) -> Result<i64, ApiError> {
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
async fn upload(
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
async fn deploy_row(s: &AppState, id: i64) -> Result<String, ApiError> {
    let _guard = nginx::LOCK.lock().await;
    let mut tx = s.db.begin().await?;
    let r=sqlx::query("SELECT deploy_subdir,primary_domain,fullchain_pem,privkey_encrypted,trigger_reload FROM ssl_certificates WHERE id=? FOR UPDATE").bind(id).fetch_optional(&mut *tx).await?.ok_or_else(missing)?;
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
    sqlx::query("UPDATE ssl_certificates SET last_deployed_at=UTC_TIMESTAMP(),updated_at=UTC_TIMESTAMP(),last_log=RIGHT(CONCAT(COALESCE(last_log,''),'\\n证书部署 ',UTC_TIMESTAMP()),16000) WHERE id=?").bind(id).execute(&mut *tx).await?;
    nginx::apply(
        s,
        tx,
        vec![
            (dir.join("fullchain.pem"), chain.into_bytes(), 0o644),
            (dir.join("privkey.pem"), key.into_bytes(), 0o600),
        ],
        r.try_get("trigger_reload")?,
    )
    .await
}
async fn deploy(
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
struct Download {
    part: Option<String>,
}
async fn download(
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
async fn snippet(_: AuthUser, State(s): State<Shared>, Path(id): Path<i64>) -> ResultJson {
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
async fn issue(
    u: AuthUser,
    State(s): State<Shared>,
    client: Client,
    Path(id): Path<i64>,
    opts: Option<Json<Value>>,
) -> ResultJson {
    audit(
        &s,
        "ssl",
        "cert_issue",
        &u.username,
        &client.ip,
        &id.to_string(),
        "提交签发",
    )
    .await;
    start_issue(s.clone(), id, opts.map_or(json!({}), |x| x.0)).await?;
    Ok(ok(one(&s, id).await?))
}
async fn start_issue(s: Shared, id: i64, opts: Value) -> Result<(), ApiError> {
    // Do not abandon the DNS challenge or leave an issuing row behind on disconnect.
    tokio::spawn(async move {
        let payload = {
            let _guard = nginx::LOCK.lock().await;
            let v = one(&s, id).await?;
            if v["source"] != "acme" {
                return Err(bad("此证书尚未关联 ACME"));
            }
            let wait = range(opts.get("propagation_wait_secs").unwrap_or(&json!(60)), 5, 300)?;
            let account = row_json(&sqlx::query(
                "SELECT a.id,a.directory_url,a.email,a.account_key_encrypted,a.eab_kid,a.eab_hmac_encrypted,d.provider,d.credentials_encrypted FROM ssl_acme_accounts a JOIN ssl_dns_accounts d ON d.id=? WHERE a.id=?"
            ).bind(num(&v["dns_account_id"])).bind(num(&v["acme_account_id"])).fetch_optional(&s.db).await?.ok_or_else(missing)?)?;
            let dec = |k: &str| account[k].as_str().map(decrypt).transpose();
            let payload = json!({
                "directory_url": account["directory_url"], "email": account["email"],
                "account_key_pem": dec("account_key_encrypted")?, "eab_kid": account["eab_kid"],
                "eab_hmac_key": dec("eab_hmac_encrypted")?, "domains": cert_domains(&v["domains"], true)?,
                "key_type": v["key_type"], "dns_provider": account["provider"],
                "dns_credentials_json": dec("credentials_encrypted")?, "propagation_wait_secs": wait,
                "propagation_check_doh": opts["propagation_check_doh"].as_bool().unwrap_or(true)
            });
            if sqlx::query(
                "UPDATE ssl_certificates SET status='issuing',last_error=NULL,last_log='正在申请 ACME 证书',updated_at=UTC_TIMESTAMP() WHERE id=? AND (status<>'issuing' OR updated_at<UTC_TIMESTAMP()-INTERVAL 2 HOUR)"
            ).bind(id).execute(&s.db).await?.rows_affected() == 0 {
                return Err(ApiError::conflict("证书正在签发"));
            }
            payload
        };
        let result = match request_certificate(payload).await {
            Ok(result) => result,
            Err((message, log)) => {
                record_failure(&s,id,&message,&log).await?;
                return Err(ApiError::new(axum::http::StatusCode::BAD_GATEWAY, 10502, message));
            }
        };
        if let Err(error) = complete_issue(&s, id, result).await {
            // A deployment failure after commit has its own message on an active certificate.
            let message = "证书校验或保存失败，请检查证书链、密钥与数据库";
            record_failure(&s, id, message, message).await?;
            return Err(error);
        }
        Ok(())
    }).await.map_err(|_| fail("签发任务中断"))?
}

async fn record_failure(s: &AppState, id: i64, message: &str, log: &str) -> Result<(), ApiError> {
    sqlx::query("UPDATE ssl_certificates SET status='failed',last_error=?,last_log=?,updated_at=UTC_TIMESTAMP() WHERE id=? AND status='issuing'")
        .bind(message).bind(log).bind(id).execute(&s.db).await?;
    Ok(())
}

// Provider response bodies and ACME logs may contain URLs, TXT values, key IDs
// and credentials. Only render known events and fixed hints, never raw strings.
fn acme_failure(result: &Value) -> (String, String) {
    let mut stage = "ACME 初始化";
    let mut events = Vec::new();
    for line in result["logs"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
    {
        let line = line.split_once("] ").map_or(line, |(_, message)| message);
        let event = if line.starts_with("连接 ACME Directory") {
            stage = "连接 CA";
            "连接 CA"
        } else if line.starts_with("ACME 账户就绪") {
            stage = "创建订单";
            "ACME 账户已就绪"
        } else if line.starts_with("已创建 ACME 订单") {
            stage = "获取域名授权";
            "已创建 ACME 订单"
        } else if line.starts_with("通过 ") && line.contains("添加 TXT 记录") {
            stage = "创建 DNS TXT 记录";
            stage
        } else if line.starts_with("TXT 记录已创建") {
            stage = "等待 DNS 生效";
            "已创建 TXT 记录"
        } else if line.starts_with("DoH 已检测到") {
            "已检测到 TXT 记录"
        } else if line.starts_with("DoH 探测超时") {
            "DNS 探测超时，继续向 CA 提交验证"
        } else if line.starts_with("通知 ACME 验证") || line.starts_with("域名授权已有效")
        {
            stage = "DNS-01 验证";
            stage
        } else if line.starts_with("订单已就绪") {
            stage = "提交 CSR";
            "域名授权已通过"
        } else if line.starts_with("正在下载 fullchain") {
            stage = "下载证书链";
            stage
        } else if line.starts_with("清理 DNS TXT 记录失败") {
            "清理 TXT 失败，请手动检查 DNS 记录"
        } else if line.starts_with("已清理 DNS TXT") {
            "已清理 TXT 记录"
        } else {
            continue;
        };
        events.push(event);
    }
    let error = val(&result["error"]).to_ascii_lowercase();
    if error.starts_with("acme 账户") || error.starts_with("eab ") {
        stage = "ACME 账户验证";
    }
    let hint = if error.contains("badcsr") {
        "CA 拒绝了证书请求（badCSR），请核对 CSR 中的域名与订单是否一致"
    } else if error.contains(":caa") || error.contains("caa record") {
        "请检查域名及其上级域名的 CAA 记录是否允许当前 CA 签发"
    } else if error.contains("ratelimited") || error.contains("http 429") {
        "服务商已限流，请稍后重试，避免连续提交申请"
    } else if error.contains("timed out") || error.contains("timeout") || error.contains("超时") {
        "请求超时，请检查服务器网络及 DNS 解析"
    } else if stage == "创建 DNS TXT 记录" {
        if error.contains("http 403") || error.contains("http 401") {
            "DNS 服务拒绝访问，请检查凭据和公网域名的 TXT 读写权限"
        } else if error.contains("未找到匹配") {
            "请检查 DNS 账户是否管理该公网域名"
        } else {
            "请检查 DNS 写入权限及是否已有同名 TXT 记录"
        }
    } else if stage == "DNS-01 验证" || error.contains(":dns") {
        "请检查权威 DNS 的 _acme-challenge TXT 记录是否生效，必要时延长等待时间"
    } else if stage == "ACME 账户验证" || error.contains("externalaccountrequired") {
        "请检查 ACME 账户密钥、邮箱及 CA 要求的 EAB 配置"
    } else if stage == "提交 CSR" {
        "请检查订单域名和密钥类型是否符合 CA 要求"
    } else {
        "请检查 CA 地址、网络连通性和域名配置"
    };
    let message = format!("{stage}失败，{hint}");
    events.push(&message);
    (message.clone(), events.join("\n"))
}

async fn request_certificate(payload: Value) -> Result<Value, (String, String)> {
    let failed = |message: &str| (message.to_owned(), message.to_owned());
    let raw = tokio::task::spawn_blocking(move || {
        acme::acme_issue_certificate_json(&payload.to_string())
    })
    .await
    .map_err(|_| failed("CA 请求中断，请查看网关运行状态"))?
    .map_err(|_| failed("无法构造签发请求，请检查 ACME 和 DNS 配置"))?;
    let result: Value = serde_json::from_str(&raw).map_err(|_| failed("无法解析签发结果"))?;
    if !boolean(&result["ok"]) {
        return Err(acme_failure(&result));
    }
    Ok(result)
}
async fn complete_issue(s: &AppState, id: i64, result: Value) -> Result<(), ApiError> {
    let chain = val(&result["fullchain_pem"]);
    let key = val(&result["privkey_pem"]);
    let info = pair(chain, key)?;
    let issuer = if info.issuer_org.is_empty() {
        info.issuer_cn
    } else {
        info.issuer_org
    };
    let mut tx = s.db.begin().await?;
    let v = row_json(
        &sqlx::query(
            "SELECT acme_account_id,auto_deploy FROM ssl_certificates WHERE id=? FOR UPDATE",
        )
        .bind(id)
        .fetch_one(&mut *tx)
        .await?,
    )?;
    let certkey = encrypt(&format!("{key}\n"))?;
    let accountkey = result["account_key_pem"]
        .as_str()
        .map(encrypt)
        .transpose()?;
    sqlx::query("UPDATE ssl_acme_accounts SET account_key_encrypted=COALESCE(?,account_key_encrypted),account_url=COALESCE(?,account_url),updated_at=UTC_TIMESTAMP() WHERE id=?").bind(accountkey).bind(result["account_url"].as_str()).bind(num(&v["acme_account_id"])).execute(&mut *tx).await?;
    sqlx::query("UPDATE ssl_certificates SET fullchain_pem=?,privkey_encrypted=?,issuer=?,serial_number=?,fingerprint_sha256=?,not_before=?,not_after=?,last_issued_at=UTC_TIMESTAMP(),last_error=NULL,status='active',last_log='ACME 签发成功',updated_at=UTC_TIMESTAMP() WHERE id=?")
 .bind(format!("{chain}\n")).bind(certkey).bind(issuer).bind(info.serial_hex).bind(info.fingerprint_sha256).bind(parse_time(&info.not_before)?).bind(parse_time(&info.not_after)?).bind(id).execute(&mut *tx).await?;
    tx.commit().await?;
    if boolean(&v["auto_deploy"]) && deploy_row(s, id).await.is_err() {
        sqlx::query("UPDATE ssl_certificates SET last_error='签发成功，自动部署失败' WHERE id=?")
            .bind(id)
            .execute(&s.db)
            .await?;
        return Err(fail("证书已签发，但自动部署失败"));
    }
    Ok(())
}
pub(super) fn schedule(s: Shared) {
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_secs(90)).await;
        loop {
            jobs::scheduled(&s, "certificates").await;
            tokio::time::sleep(Duration::from_secs(21600)).await;
        }
    });
}
pub(super) async fn renew(s: &Shared) -> Result<(), ApiError> {
    let cfg = alerts::load(s).await?;
    let mut failed = false;
    let warning = num(&cfg["alert_ssl_expiring_days"]);
    let due:Vec<i64>=sqlx::query_scalar("SELECT id FROM ssl_certificates WHERE source='acme' AND auto_renew=1 AND (not_after IS NULL OR not_after<=UTC_TIMESTAMP()+INTERVAL renew_before_days DAY) AND (status NOT IN ('failed','issuing') OR updated_at<UTC_TIMESTAMP()-INTERVAL 6 HOUR)").fetch_all(&s.db).await?;
    for id in due {
        if start_issue(s.clone(), id, json!({})).await.is_err() {
            failed = true;
            if !boolean(&cfg["alert_ssl_failure"]) {
                continue;
            }
            alert(
                s,
                &format!("ssl_failure_{id}"),
                "证书续签失败",
                &format!("请检查证书 #{id} 的配置与部署日志"),
            )
            .await
        }
    }
    if boolean(&cfg["enabled"]) && boolean(&cfg["alert_ssl_failure"]) && warning > 0 {
        for v in list(s).await? {
            if let Some(days) = v["days_remaining"].as_i64().filter(|n| *n <= warning) {
                alert(
                    s,
                    &format!("ssl_expiring_{}", v["id"]),
                    "证书到期提醒",
                    &if days < 0 {
                        format!("{} 已过期 {} 天", val(&v["primary_domain"]), -days)
                    } else {
                        format!("{} 距到期还有 {days} 天", val(&v["primary_domain"]))
                    },
                )
                .await
            }
        }
    }
    if failed {
        return Err(bad("部分证书续签失败，请查看签发记录"));
    }
    Ok(())
}
/// Restore valid PEM pairs after importing a database. Validate and decrypt all
/// inputs before touching any active key or reloading the reverse proxy.
pub async fn refresh_certs(s: &AppState) -> Result<usize, ApiError> {
    let _guard = nginx::LOCK.lock().await;
    let mut tx = s.db.begin().await?;
    let rows=sqlx::query("SELECT id,deploy_subdir,primary_domain,fullchain_pem,privkey_encrypted FROM ssl_certificates WHERE fullchain_pem IS NOT NULL AND privkey_encrypted IS NOT NULL AND (not_after IS NULL OR not_after>UTC_TIMESTAMP()) ORDER BY id FOR UPDATE").fetch_all(&mut *tx).await?;
    let mut files = Vec::new();
    for row in &rows {
        let dir = s.config.cert_dir.join(subdir(
            row.try_get("deploy_subdir")?,
            row.try_get("primary_domain")?,
        )?);
        let key = decrypt(row.try_get("privkey_encrypted")?)?;
        let chain: &str = row.try_get("fullchain_pem")?;
        pair(chain, &key)?;
        files.push((dir.join("fullchain.pem"), chain.as_bytes().to_vec(), 0o644));
        files.push((dir.join("privkey.pem"), key.into_bytes(), 0o600));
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

fn read_tls(mut input: impl std::io::Read, separate: bool) -> Result<(String, String), ApiError> {
    use std::io::Read;
    const LIMIT: u64 = 1024 * 1024;
    let mut data = vec![];
    input
        .by_ref()
        .take(LIMIT + 1)
        .read_to_end(&mut data)
        .map_err(|_| bad("读取证书失败"))?;
    if data.len() > LIMIT as usize {
        return Err(bad("证书输入超过 1 MiB"));
    }
    if separate {
        let text = std::str::from_utf8(&data).map_err(|_| bad("证书不是 PEM 文本"))?;
        let (chain, key) = text.split_once('\0').ok_or_else(|| bad("缺少证书或私钥"))?;
        return Ok((chain.trim().into(), key.trim().into()));
    }
    let mut zip =
        zip::ZipArchive::new(std::io::Cursor::new(data)).map_err(|_| bad("证书 ZIP 格式错误"))?;
    let mut member = |name: &str| -> Result<String, ApiError> {
        let f = zip
            .by_name(name)
            .map_err(|_| bad("ZIP 根目录缺少 fullchain.pem 或 privkey.pem"))?;
        let mut data = String::new();
        f.take(LIMIT + 1)
            .read_to_string(&mut data)
            .map_err(|_| bad("证书 ZIP 文件不可读"))?;
        if data.len() > LIMIT as usize {
            return Err(bad("证书超过 1 MiB"));
        }
        Ok(data.trim().into())
    };
    Ok((member("fullchain.pem")?, member("privkey.pem")?))
}
fn trusted_leaf(host: &str, chain: &str) -> Result<Vec<u8>, ApiError> {
    use openssl::{
        stack::Stack,
        x509::{
            store::X509StoreBuilder,
            verify::{X509CheckFlags, X509VerifyParam},
            X509PurposeId, X509StoreContext,
        },
    };
    let invalid = |_| bad("无法校验证书链，请检查域名和签发机构");
    let certs = X509::stack_from_pem(chain.as_bytes()).map_err(invalid)?;
    let (leaf, others) = certs.split_first().ok_or_else(|| bad("证书为空"))?;
    if !leaf
        .subject_alt_names()
        .is_some_and(|san| san.iter().any(|n| n.dnsname().is_some()))
    {
        return Err(bad("证书缺少 DNS SAN"));
    }
    let mut intermediates = Stack::new().map_err(invalid)?;
    for cert in others {
        intermediates.push(cert.clone()).map_err(invalid)?
    }
    let mut params = X509VerifyParam::new().map_err(invalid)?;
    params
        .set_hostflags(X509CheckFlags::NO_PARTIAL_WILDCARDS | X509CheckFlags::NEVER_CHECK_SUBJECT);
    params.set_host(host).map_err(invalid)?;
    params
        .set_purpose(X509PurposeId::SSL_SERVER)
        .map_err(invalid)?;
    let mut trust = X509StoreBuilder::new().map_err(invalid)?;
    trust.set_default_paths().map_err(invalid)?;
    trust.set_param(&params).map_err(invalid)?;
    let mut ctx = X509StoreContext::new().map_err(invalid)?;
    if !ctx
        .init(&trust.build(), leaf, &intermediates, |c| c.verify_cert())
        .map_err(invalid)?
    {
        return Err(bad("证书不可信、域名不匹配或已过期"));
    }
    leaf.to_der().map_err(invalid)
}
async fn probe(host: &str, expected: Vec<u8>) -> Result<(), ApiError> {
    // Use the same trust anchors as the container's openssl and curl, including
    // private roots installed with update-ca-certificates.
    let mut builder = reqwest::Client::builder();
    if let Ok(pem) = tokio::fs::read("/etc/ssl/certs/ca-certificates.crt").await {
        for cert in
            reqwest::Certificate::from_pem_bundle(&pem).map_err(|_| fail("系统 CA 列表无效"))?
        {
            builder = builder.add_root_certificate(cert);
        }
    }
    let client = builder
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .tls_info(true)
        .timeout(Duration::from_secs(2))
        .resolve(host, "127.0.0.1:443".parse().unwrap())
        .build()
        .map_err(|_| fail("无法创建证书检查客户端"))?;
    for _ in 0..10 {
        tokio::time::sleep(Duration::from_millis(300)).await;
        if let Ok(r) = client.get(format!("https://{host}/setup")).send().await {
            if r.status().as_u16() == 200
                && r.extensions()
                    .get::<reqwest::tls::TlsInfo>()
                    .and_then(|t| t.peer_certificate())
                    == Some(expected.as_slice())
            {
                return Ok(());
            }
        }
    }
    Err(fail("后台证书或 HTTPS 初始化页面验证失败"))
}
/// CLI bootstrap: a ZIP or a NUL-separated pair of PEM files from stdin.
pub async fn bootstrap_tls(s: &AppState, separate: bool) -> Result<(), ApiError> {
    let host = format!("admin.{}", s.config.site_domain.to_ascii_lowercase());
    let origin = reqwest::Url::parse(&env("RP_ORIGIN")).map_err(|_| bad("请配置 RP_ORIGIN"))?;
    if origin.scheme() != "https"
        || origin.host_str() != Some(&host)
        || host.len() > 120
        || !nginx::valid_domain(&host)
    {
        return Err(bad(
            "首次导入仅支持站点的 admin 子域，请核对 RP_ORIGIN 与 SITE_DOMAIN",
        ));
    }
    let (chain, key) = tokio::task::spawn_blocking(move || read_tls(std::io::stdin(), separate))
        .await
        .map_err(|_| fail("无法读取输入"))??;
    pair(&chain, &key)?;
    let der = trusted_leaf(&host, &chain)?;
    let _guard = nginx::LOCK.lock().await;
    let dir = s.config.cert_dir.join(&host);
    let mut tx = s.db.begin().await?;
    if sqlx::query_scalar::<_, i64>(
        "SELECT id FROM ssl_certificates WHERE deploy_subdir=? LIMIT 1 FOR UPDATE",
    )
    .bind(&host)
    .fetch_optional(&mut *tx)
    .await?
    .is_some()
    {
        return Err(ApiError::conflict("已有后台证书记录，请在后台管理"));
    }
    let id = insert_upload(
        &mut tx,
        &json!({"name":host,"deploy_subdir":host,"fullchain_pem":chain,"privkey_pem":key}),
    )
    .await?;
    sqlx::query("UPDATE ssl_certificates SET last_deployed_at=UTC_TIMESTAMP() WHERE id=?")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    tokio::fs::create_dir_all(&s.config.cert_dir)
        .await
        .map_err(|_| fail("无法创建证书根目录"))?;
    tokio::fs::DirBuilder::new()
        .mode(0o700)
        .create(&dir)
        .await
        .map_err(|_| ApiError::conflict("证书目录已存在或不可写"))?;
    let files = vec![
        (
            dir.join("fullchain.pem"),
            format!("{chain}\n").into_bytes(),
            0o644,
        ),
        (
            dir.join("privkey.pem"),
            format!("{key}\n").into_bytes(),
            0o600,
        ),
    ];
    let applied = nginx::apply_checked(s, tx, files, true, probe(&host, der)).await;
    if applied.is_err() {
        let _ = tokio::fs::remove_dir(&dir).await;
    }
    applied.map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn acme_diagnostics_keep_only_known_events_and_hints() {
        let (message, log) = acme_failure(&json!({
            "error": "ACME 提交 CSR 失败 (HTTP 400): {\"type\":\"urn:ietf:params:acme:error:badCSR\",\"detail\":\"sensitive\"}",
            "logs": [
                "[2026-01-01T00:00:00Z] 连接 ACME Directory: https://ca.invalid/directory",
                "ACME 账户就绪: https://ca.invalid/account/12345",
                "TXT 记录已创建 (id=67890)",
                "订单已就绪，正在生成域名密钥 (ec256) 与 CSR...",
                "清理 DNS TXT 记录失败（请手动检查）: secret",
                "签发流程失败: sensitive"
            ]
        }));
        assert!(message.contains("提交 CSR") && message.contains("badCSR"));
        assert!(log.contains("清理 TXT 失败") && log.contains(&message));
        for raw in ["https://", "12345", "67890", "secret", "sensitive"] {
            assert!(!log.contains(raw));
        }
    }

    #[test]
    fn acme_diagnostics_identify_failure_stage_and_reason() {
        for (event, error, hint) in [
            (
                "通过 huawei 添加 TXT 记录",
                "华为云 DNS API 错误 (HTTP 403)",
                "TXT 读写权限",
            ),
            (
                "通知 ACME 验证 DNS-01",
                "urn:ietf:params:acme:error:dns",
                "_acme-challenge",
            ),
            (
                "通知 ACME 验证 DNS-01",
                "urn:ietf:params:acme:error:caa",
                "CAA",
            ),
            (
                "ACME 账户就绪",
                "urn:ietf:params:acme:error:rateLimited",
                "限流",
            ),
            ("连接 ACME Directory", "operation timed out", "超时"),
            ("连接 ACME Directory", "ACME 账户注册失败", "账户密钥"),
        ] {
            let (message, _) = acme_failure(&json!({"logs":[event],"error":error}));
            assert!(message.contains(hint), "{message}");
        }
    }

    #[test]
    fn bootstrap_pair_and_zip_are_bounded() {
        use std::io::{Cursor, Write};
        let expected = ("chain".into(), "key".into());
        assert_eq!(read_tls(&b"chain\n\0key\n"[..], true).unwrap(), expected);
        assert!(read_tls(&b"chain"[..], true).is_err());
        assert!(read_tls(&vec![0; 1024 * 1024 + 1][..], true).is_err());
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for (name, content) in [("fullchain.pem", "chain"), ("privkey.pem", "key")] {
            zip.start_file(name, zip::write::SimpleFileOptions::default())
                .unwrap();
            zip.write_all(content.as_bytes()).unwrap();
        }
        let data = zip.finish().unwrap().into_inner();
        assert_eq!(read_tls(&data[..], false).unwrap(), expected);
    }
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
    #[test]
    fn dns_mask() {
        let provider = provider(&DNS, "cloudflare").unwrap();
        let key = val(&provider["fields"]
            .as_array()
            .unwrap()
            .iter()
            .find(|f| boolean(&f["secret"]))
            .unwrap()["key"]);
        let old = json!({(key):"private"});
        let updated = normalized_credentials(provider, &old, &json!({(key):""})).unwrap();
        assert_eq!(updated[key], "private");
    }
}
