use super::*;
use qingci_accel::dns_providers;
pub(super) fn router() -> Router<Shared> {
    Router::new()
        .route("/ssl/dns-accounts", get(dns_accounts).post(add_dns))
        .route("/ssl/dns-accounts/{id}", put(edit_dns).delete(delete_dns))
        .route("/ssl/dns-accounts/{id}/verify", post(verify_dns))
        .route("/ssl/acme-accounts", get(acme_accounts).post(add_acme))
        .route(
            "/ssl/acme-accounts/{id}",
            put(edit_acme).delete(delete_acme),
        )
}
pub(super) static DNS: LazyLock<Vec<Value>> =
    LazyLock::new(|| serde_json::from_str(include_str!("../dns_providers.json")).unwrap());
pub(super) static CA: LazyLock<Vec<Value>> =
    LazyLock::new(|| serde_json::from_str(include_str!("../acme_providers.json")).unwrap());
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
pub(super) async fn accounts(s: &AppState, dns: bool) -> Result<Vec<Value>, ApiError> {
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

#[cfg(test)]
mod tests {
    use super::*;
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
