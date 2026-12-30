use super::material::deploy_row;
use super::*;
pub(super) async fn issue(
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
pub(super) async fn start_issue(s: Shared, id: i64, opts: Value) -> Result<(), ApiError> {
    // Do not abandon the DNS challenge or leave an issuing row behind on disconnect.
    crate::background::spawn_write(async move {
        let payload = {
            let _guard = crate::edge::LOCK.lock().await;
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
pub(in crate::operations) async fn renew(s: &Shared) -> Result<(), ApiError> {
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
}
