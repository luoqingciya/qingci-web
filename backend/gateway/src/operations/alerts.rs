use super::*;
use base64::Engine;
use chrono::Timelike;
use hmac::{Hmac, Mac};
use lettre::{transport::smtp::authentication::Credentials, Message, SmtpTransport, Transport};
use sha2::Sha256;

pub(super) fn router() -> Router<Shared> {
    Router::new()
        .route(
            "/ops/alerts/config",
            axum::routing::get(get_config).put(save),
        )
        .route("/ops/alerts/test", post(test))
}
// Keep the last saved settings in process memory (secrets remain encrypted). A
// database outage cannot use the ordinary DB-backed delivery/cooldown path.
static LAST_CONFIG: Mutex<Option<Value>> = Mutex::const_new(None);
pub(super) async fn load(s: &AppState) -> ResultValue {
    let query = || sqlx::query("SELECT * FROM ops_alert_configs WHERE id=1");
    let row = if let Some(row) = query().fetch_optional(&s.db).await? {
        row
    } else {
        sqlx::query(
            "INSERT IGNORE INTO ops_alert_configs (id,updated_at) VALUES(1,UTC_TIMESTAMP())",
        )
        .execute(&s.db)
        .await?;
        query().fetch_one(&s.db).await?
    };
    let cfg = row_json(&row)?;
    *LAST_CONFIG.lock().await = Some(cfg.clone());
    Ok(cfg)
}
const SECRETS: [&str; 3] = ["smtp_password", "webhook_url", "webhook_secret"];
fn public(mut cfg: Value) -> Value {
    for key in SECRETS {
        let k = format!("{key}_encrypted");
        cfg[format!("has_{key}")] = json!(!val(&cfg[&k]).is_empty());
        cfg.as_object_mut().unwrap().remove(&k);
    }
    cfg["env_smtp_ready"] = json!(["SMTP_HOST", "SMTP_USER", "SMTP_PASSWORD", "NOTIFY_EMAIL"]
        .iter()
        .all(|k| !env(k).is_empty()));
    cfg
}
async fn get_config(_: AuthUser, State(s): State<Shared>) -> ResultJson {
    Ok(ok(public(load(&s).await?)))
}
async fn save(
    u: AuthUser,
    State(s): State<Shared>,
    client: Client,
    Json(v): Json<Value>,
) -> ResultJson {
    load(&s).await?;
    let mut q = sqlx::QueryBuilder::<sqlx::MySql>::new(
        "UPDATE ops_alert_configs SET updated_at=UTC_TIMESTAMP()",
    );
    for key in [
        "enabled",
        "smtp_enabled",
        "webhook_enabled",
        "alert_ssl_failure",
        "alert_backup_failure",
        "alert_resource_enabled",
        "todo_digest_enabled",
        "quiet_hours_enabled",
        "alert_login_new_device",
        "alert_recovery_enabled",
    ] {
        if let Some(x) = v.get(key) {
            q.push(format!(",{key}="))
                .push_bind(x.as_bool().ok_or_else(|| bad("告警开关必须为布尔值"))?);
        }
    }
    for (key, min, max) in [
        ("smtp_port", 1, 65535),
        ("alert_ssl_expiring_days", 1, 90),
        ("disk_threshold_pct", 50, 99),
        ("memory_threshold_pct", 50, 99),
        ("todo_digest_hour", 0, 23),
        ("cooldown_minutes", 5, 1440),
        ("quiet_start_hour", 0, 23),
        ("quiet_end_hour", 0, 23),
        ("audit_retain_days", 7, 3650),
    ] {
        if let Some(x) = v.get(key) {
            q.push(format!(",{key}=")).push_bind(range(x, min, max)?);
        }
    }
    for key in [
        "smtp_host",
        "smtp_user",
        "smtp_from",
        "notify_email",
        "webhook_provider",
    ] {
        if let Some(x) = v.get(key) {
            let value = val(x);
            if value.chars().count() > 255 || value.contains(['\r', '\n']) {
                return Err(bad("告警参数无效"));
            }
            if key == "webhook_provider"
                && !matches!(
                    value,
                    "generic" | "wecom" | "dingtalk" | "bark" | "telegram"
                )
            {
                return Err(bad("未知的 Webhook 服务商"));
            }
            q.push(format!(",{key}=")).push_bind(value);
        }
    }
    for key in SECRETS {
        if let Some(x) = v[key].as_str() {
            let x = x.trim();
            if !x.is_empty() && key == "webhook_url" {
                validate_url(x)?
            }
            if x.len() > 2000 {
                return Err(bad("通知配置过长"));
            }
            q.push(format!(",{key}_encrypted="))
                .push_bind(if x.is_empty() {
                    None
                } else {
                    Some(encrypt(x)?)
                });
        }
    }
    q.push(" WHERE id=1").build().execute(&s.db).await?;
    audit(
        &s,
        "ops",
        "alert_config_update",
        &u.username,
        &client.ip,
        "",
        "更新告警配置",
    )
    .await;
    let cfg = load(&s).await?;
    Ok(ok(public(cfg)))
}
fn get(v: &Value, key: &str) -> String {
    if val(&v[key]).is_empty() {
        env(&key.to_ascii_uppercase())
    } else {
        val(&v[key]).to_owned()
    }
}
fn secret(v: &Value, key: &str) -> Result<String, ApiError> {
    v[format!("{key}_encrypted")]
        .as_str()
        .map(decrypt)
        .transpose()
        .map(|x| x.unwrap_or_default())
}
async fn mail(v: &Value, title: &str, body: &str) -> Result<(), ApiError> {
    let host = get(v, "smtp_host");
    let user = get(v, "smtp_user");
    let mut from = get(v, "smtp_from");
    let to = get(v, "notify_email");
    let password = secret(v, "smtp_password")?;
    let password = if password.is_empty() {
        env("SMTP_PASSWORD")
    } else {
        password
    };
    if [host.as_str(), user.as_str(), &password, &to].contains(&"") {
        return Err(bad("请先完成 SMTP 配置"));
    }
    if from.is_empty() {
        from = user.clone()
    }
    let port = if val(&v["smtp_host"]).is_empty() {
        env_num("SMTP_PORT", 465)
    } else {
        num(&v["smtp_port"])
    };
    let email = Message::builder()
        .from(from.parse().map_err(|_| bad("发件地址无效"))?)
        .to(to.parse().map_err(|_| bad("收件地址无效"))?)
        .subject(title)
        .body(body.to_string())
        .map_err(|_| bad("邮件格式无效"))?;
    tokio::task::spawn_blocking(move || {
        let builder = if port == 465 {
            SmtpTransport::relay(&host)
        } else {
            SmtpTransport::starttls_relay(&host)
        }
        .map_err(|_| bad("SMTP TLS 配置无效"))?;
        builder
            .port(port as u16)
            .credentials(Credentials::new(user, password))
            .timeout(Some(Duration::from_secs(15)))
            .build()
            .send(&email)
            .map_err(|_| fail("SMTP 发送失败"))?;
        Ok(())
    })
    .await
    .map_err(|_| fail("SMTP 任务中断"))?
}
pub async fn send_email(subject: &str, body: &str) -> bool {
    mail(&Value::Null, subject, body).await.is_ok()
}
async fn hook(
    s: &AppState,
    v: &Value,
    subject: &str,
    body: &str,
    level: &str,
) -> Result<(), ApiError> {
    let url = secret(v, "webhook_url")?;
    validate_url(&url)?;
    let mut target = reqwest::Url::parse(&url).map_err(|_| bad("Webhook 地址无效"))?;
    let secret = secret(v, "webhook_secret")?;
    let provider = val(&v["webhook_provider"]);
    let payload = match provider {
        "wecom" => {
            json!({"msgtype":"markdown","markdown":{"content":format!("### {subject}\n{body}")}})
        }
        "dingtalk" => {
            if !secret.is_empty() {
                let ts = Utc::now().timestamp_millis().to_string();
                let mut mac = Hmac::<Sha256>::new_from_slice(secret.as_bytes())
                    .map_err(|_| bad("Webhook 密钥无效"))?;
                mac.update(format!("{ts}\n{secret}").as_bytes());
                let sign =
                    base64::engine::general_purpose::STANDARD.encode(mac.finalize().into_bytes());
                target
                    .query_pairs_mut()
                    .append_pair("timestamp", &ts)
                    .append_pair("sign", &sign);
            }
            json!({"msgtype":"markdown","markdown":{"title":subject,"text":format!("### {subject}\n\n{body}")}})
        }
        "bark" => json!({"title":subject,"body":body,"group":s.config.app_name}),
        "telegram" => {
            json!({"chat_id":secret,"text":format!("{subject}\n\n{body}"),"disable_web_page_preview":true})
        }
        _ => {
            json!({"app":s.config.app_name,"level":level,"title":subject,"content":body,"timestamp":Utc::now()})
        }
    };
    let resp = s
        .http_client
        .post(target)
        .timeout(Duration::from_secs(15))
        .json(&payload)
        .send()
        .await
        .map_err(|_| fail("Webhook 连接失败"))?;
    if !resp.status().is_success() {
        return Err(fail("Webhook 服务返回错误状态"));
    }
    if matches!(provider, "dingtalk" | "wecom" | "telegram" | "bark") {
        let info = resp
            .json::<Value>()
            .await
            .map_err(|_| fail("Webhook 响应格式无效"))?;
        if !(match provider {
            "telegram" => boolean(&info["ok"]),
            "bark" => info["code"] == 200,
            _ => info["errcode"] == 0,
        }) {
            return Err(fail("Webhook 服务未接受消息"));
        }
    }
    Ok(())
}
fn now() -> chrono::DateTime<chrono_tz::Tz> {
    Utc::now().with_timezone(
        &env("LOG_TIMEZONE")
            .parse()
            .unwrap_or(chrono_tz::Asia::Shanghai),
    )
}
fn quiet(hour: i64, start: i64, end: i64) -> bool {
    if start < end {
        (start..end).contains(&hour)
    } else {
        start != end && (hour >= start || hour < end)
    }
}
static DELIVERY: Mutex<()> = Mutex::const_new(());
async fn deliver(
    s: &AppState,
    key: &str,
    title: &str,
    message: &str,
    channel: &str,
) -> ResultValue {
    let _lock = DELIVERY.lock().await;
    let cfg = load(s).await?;
    let test = key == "manual_test";
    let mut res = json!({"skipped":false,"sent":false,"reason":null,"smtp":null,"webhook":null});
    let recovery = key.ends_with("_recovery");
    let level = if test || recovery || key.starts_with("todo_digest") {
        "info"
    } else {
        "warning"
    };
    if !test
        && (!boolean(&cfg["enabled"])
            || key.starts_with("backup") && !boolean(&cfg["alert_backup_failure"])
            || key.contains("new_device") && !boolean(&cfg["alert_login_new_device"]))
    {
        res["skipped"] = json!(true);
        res["reason"] = json!("告警未启用");
        return Ok(res);
    }
    let cooldown = format!(
        "alert_cooldown:{}",
        key.chars().take(82).collect::<String>()
    );
    if !test {
        let last = kv(s, &cooldown).await?;
        if chrono::DateTime::parse_from_rfc3339(val(&last["sent_at"])).is_ok_and(|t| {
            Utc::now().signed_duration_since(t).num_minutes() < num(&cfg["cooldown_minutes"])
        }) {
            res["skipped"] = json!(true);
            res["reason"] = json!("冷却中");
            return Ok(res);
        }
    }
    let mut channels = vec![];
    let mut errors = vec![];
    let subject = format!("[{}] {title}", s.config.app_name);
    if !test
        && boolean(&cfg["quiet_hours_enabled"])
        && quiet(
            now().hour() as i64,
            num(&cfg["quiet_start_hour"]),
            num(&cfg["quiet_end_hour"]),
        )
    {
        res["skipped"] = json!(true);
        res["reason"] = json!("静默时段")
    } else {
        for name in ["smtp", "webhook"] {
            if channel == name || channel == "all" && boolean(&cfg[format!("{name}_enabled")]) {
                channels.push(name);
                let result = if name == "smtp" {
                    mail(&cfg, &subject, message).await
                } else {
                    hook(s, &cfg, &subject, message, level).await
                };
                if result.is_ok() {
                    res["sent"] = json!(true);
                    res[name] = json!({"ok":true,"error":null})
                } else {
                    let err = format!("{name} 发送失败，请核对配置和网络");
                    errors.push(err.clone());
                    res[name] = json!({"ok":false,"error":err})
                }
            }
        }
        if channels.is_empty() {
            res["skipped"] = json!(true);
            res["reason"] = json!("未启用告警通道")
        }
    }
    let status = if boolean(&res["sent"]) {
        if !test {
            set_kv(
                &mut *s.db.acquire().await?,
                &cooldown,
                &json!({"sent_at":Utc::now()}),
            )
            .await?;
        }
        if errors.is_empty() {
            "sent"
        } else {
            "partial"
        }
    } else if boolean(&res["skipped"]) {
        errors.push(val(&res["reason"]).into());
        "suppressed"
    } else {
        "failed"
    };
    sqlx::query("INSERT INTO ops_alert_history(alert_key,subject,level,status,channels,detail,created_at) VALUES(?,?,?,?,?,?,UTC_TIMESTAMP())").bind(key.chars().take(120).collect::<String>()).bind(title.chars().take(255).collect::<String>()).bind(level).bind(status).bind(channels.join(",")).bind(errors.join("，")).execute(&s.db).await?;
    Ok(res)
}
pub async fn alert(s: &AppState, key: &str, title: &str, message: &str) {
    if let Err(err) = deliver(s, key, title, message, "all").await {
        tracing::warn!("alert failed: {err:?}")
    }
}
async fn test(
    u: AuthUser,
    State(s): State<Shared>,
    client: Client,
    Json(v): Json<Value>,
) -> ResultJson {
    let kind = v["channel"].as_str().unwrap_or("all");
    if !matches!(kind, "all" | "smtp" | "webhook") {
        return Err(bad("不支持的告警通道"));
    }
    let result = deliver(
        &s,
        "manual_test",
        "运维告警通道测试",
        &format!("这是一条由管理员 {} 触发的测试消息。", u.username),
        kind,
    )
    .await?;
    audit(
        &s,
        "ops",
        "alert_test",
        &u.username,
        &client.ip,
        kind,
        &format!("sent={}", result["sent"]),
    )
    .await;
    Ok(ok(result))
}
pub(super) async fn notify_db_offline(s: &AppState) -> bool {
    let Some(cfg) = LAST_CONFIG.lock().await.clone() else {
        return false;
    };
    if !boolean(&cfg["enabled"])
        || !boolean(&cfg["alert_resource_enabled"])
        || boolean(&cfg["quiet_hours_enabled"])
            && quiet(
                now().hour() as i64,
                num(&cfg["quiet_start_hour"]),
                num(&cfg["quiet_end_hour"]),
            )
    {
        return false;
    }
    let title = format!("[{}] MySQL 连接异常", s.config.app_name);
    let detail = "连续两次数据库巡检未通过，请检查数据库进程、连接及磁盘空间。";
    let smtp = boolean(&cfg["smtp_enabled"]) && mail(&cfg, &title, detail).await.is_ok();
    let webhook =
        boolean(&cfg["webhook_enabled"]) && hook(s, &cfg, &title, detail, "warning").await.is_ok();
    tracing::warn!(smtp, webhook, "MySQL 连接异常，使用最近一次告警配置直发");
    smtp || webhook
}
pub(super) fn schedule(s: Shared) {
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_secs(60)).await;
        loop {
            jobs::scheduled(&s, "checks").await;
            tokio::time::sleep(Duration::from_secs(300)).await;
        }
    });
}

// Reuse the gateway's minute probes. Include no endpoint URLs or credentials in notifications.
async fn check_services(s: &AppState, cfg: &Value) -> Result<bool, ApiError> {
    let mut unavailable = Vec::new();
    if let Some(meili) = crate::routes::search::Meili::configured() {
        let ready = match meili
            .request(reqwest::Method::GET, "/health")
            .timeout(Duration::from_secs(5))
            .send()
            .await
        {
            Ok(response) if response.status().is_success() => response
                .json::<Value>()
                .await
                .is_ok_and(|v| v["status"] == "available"),
            _ => false,
        };
        if !ready {
            unavailable.push("Meilisearch".to_owned());
        }
    }
    let targets: Vec<(String,)> = sqlx::query_as(
        "SELECT CONCAT('代理 · ',name) FROM ops_proxy_rules
         WHERE enabled=1 AND health_status='down' AND last_checked_at>UTC_TIMESTAMP()-INTERVAL 10 MINUTE
         UNION ALL SELECT CONCAT('导航 · ',name) FROM platform_portal_items
         WHERE enabled=1 AND health_check_url<>'' AND health_status='down' AND last_checked_at>UTC_TIMESTAMP()-INTERVAL 10 MINUTE
         LIMIT 20"
    ).fetch_all(&s.db).await?;
    unavailable.extend(targets.into_iter().map(|(s,)| s));
    let failed = !unavailable.is_empty();
    if boolean(&cfg["enabled"]) && boolean(&cfg["alert_resource_enabled"]) {
        let key = "alert_active:services";
        let active = boolean(&kv(s, key).await?["active"]);
        if failed != active {
            let update = if failed {
                boolean(
                    &deliver(
                        s,
                        "service_failed",
                        "服务健康检查异常",
                        &unavailable.join("、"),
                        "all",
                    )
                    .await?["sent"],
                )
            } else if boolean(&cfg["alert_recovery_enabled"]) {
                boolean(
                    &deliver(
                        s,
                        "service_failed_recovery",
                        "服务巡检已恢复",
                        "当前未发现异常服务。",
                        "all",
                    )
                    .await?["sent"],
                )
            } else {
                true
            };
            if update {
                set_kv(&mut *s.db.acquire().await?, key, &json!({"active":failed})).await?;
            }
        }
    }
    Ok(failed)
}

pub(super) async fn tick(s: &AppState) -> Result<(), ApiError> {
    let cfg = load(s).await?;
    let days = num(&cfg["audit_retain_days"]).clamp(7, 3650);
    logbook::purge_expired(s, days).await?;
    let services_failed = check_services(s, &cfg).await?;
    if boolean(&cfg["enabled"]) && boolean(&cfg["alert_resource_enabled"]) {
        let data = status::telemetry().await?;
        let mem = data["container_limits"]["memory_usage_percent"]
            .as_f64()
            .or_else(|| data["memory"]["usage_percent"].as_f64())
            .unwrap_or_default();
        let mut readings = vec![("memory".to_owned(), mem, num(&cfg["memory_threshold_pct"]))];
        for disk in data["disks"].as_array().into_iter().flatten() {
            readings.push((
                format!("disk:{}", val(&disk["mount_point"])),
                disk["usage_percent"].as_f64().unwrap_or_default(),
                num(&cfg["disk_threshold_pct"]),
            ));
        }
        for (name, pct, bound) in readings {
            let key = format!("resource:{}", name.chars().take(63).collect::<String>());
            let flag = format!("alert_active:{key}");
            let prev = boolean(&kv(s, &flag).await?["active"]);
            let active = pct >= bound as f64;
            if prev != active {
                if active || boolean(&cfg["alert_recovery_enabled"]) {
                    let token = if active {
                        key
                    } else {
                        format!("{key}_recovery")
                    };
                    let result = deliver(
                        s,
                        &token,
                        if active {
                            "资源使用率过高"
                        } else {
                            "资源使用率已恢复"
                        },
                        &format!("{name} 当前使用率 {pct:.1}%，阈值 {bound}%"),
                        "all",
                    )
                    .await?;
                    if !boolean(&result["sent"]) {
                        continue;
                    }
                }
                set_kv(
                    &mut *s.db.acquire().await?,
                    &flag,
                    &json!({"active":active}),
                )
                .await?;
            }
        }
    }
    let local = now();
    let date = local.date_naive();
    if boolean(&cfg["enabled"])
        && boolean(&cfg["todo_digest_enabled"])
        && local.hour() as i64 == num(&cfg["todo_digest_hour"])
        && kv(s, "todo_digest_last_date").await?["date"] != date.to_string()
    {
        let end = local
            .date_naive()
            .succ_opt()
            .unwrap()
            .and_hms_opt(0, 0, 0)
            .unwrap()
            .and_local_timezone(local.timezone())
            .earliest()
            .ok_or_else(|| fail("无效的本地日期"))?
            .naive_utc();
        let rows: Vec<(String, NaiveDateTime)> = sqlx::query_as(
            "SELECT title,due_at FROM todos WHERE status=0 AND due_at<? ORDER BY due_at LIMIT 200",
        )
        .bind(end)
        .fetch_all(&s.db)
        .await?;
        if !rows.is_empty() {
            let lines = rows
                .into_iter()
                .map(|(title, t)| {
                    format!(
                        "- {title}（{}）",
                        t.and_utc()
                            .with_timezone(&local.timezone())
                            .format("%m-%d %H:%M")
                    )
                })
                .collect::<Vec<_>>()
                .join("\n");
            let result = deliver(
                s,
                &format!("todo_digest:{date}"),
                "每日待办提醒",
                &lines,
                "all",
            )
            .await?;
            if boolean(&result["sent"]) {
                set_kv(
                    &mut *s.db.acquire().await?,
                    "todo_digest_last_date",
                    &json!({"date":date}),
                )
                .await?;
            }
        }
    }
    if services_failed {
        return Err(bad(
            "部分服务未通过健康检查，请查看搜索、反向代理和服务导航状态",
        ));
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn overnight() {
        assert!(quiet(23, 22, 6));
        assert!(quiet(2, 22, 6));
        assert!(!quiet(6, 22, 6));
        assert!(!quiet(2, 2, 2))
    }
    #[test]
    fn no_secret() {
        let v = public(json!({"webhook_url_encrypted":"hidden"}));
        assert!(!v.to_string().contains("hidden"));
        assert_eq!(v["has_webhook_url"], true)
    }
}
