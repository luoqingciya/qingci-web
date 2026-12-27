use super::*;
use ipnet::IpNet;
use std::{
    net::IpAddr,
    path::{Path as FilePath, PathBuf},
};
use tokio::fs;

pub(super) fn router() -> Router<Shared> {
    Router::new()
        .route("/api/ssl/runtime-config", get(config).put(set_config))
        .route("/api/ssl/proxy-rules", get(proxies).post(create_proxy))
        .route(
            "/api/ssl/proxy-rules/{id}",
            put(edit_proxy).delete(delete_proxy),
        )
        .route("/api/ops/login-protection", get(protection).put(set_policy))
        .route("/api/ops/ip-ban", post(ban))
        .route("/api/ops/ip-unban", post(unban))
}
const ADV: &str = "nginx_advanced_config";
const POLICY: &str = "auth_ip_policy_v1";
const IP_FILE: &str = ".ip-blacklist.txt";
const RUNTIME_FILE: &str = ".runtime.env";
const PROXY_FILE: &str = ".proxy-rules.tsv";
pub(super) static LOCK: Mutex<()> = Mutex::const_new(());

async fn write_atomic(path: &FilePath, data: &[u8], mode: u32) -> Result<(), ApiError> {
    use tokio::io::AsyncWriteExt;
    let parent = path.parent().ok_or_else(|| bad("目录不存在"))?;
    fs::create_dir_all(parent)
        .await
        .map_err(|_| fail("无法创建配置目录"))?;
    if parent.is_symlink() || path.is_symlink() {
        return Err(bad("配置路径禁止使用符号链接"));
    }
    let tmp = parent.join(format!(".pending-{}", crate::crypto::random_code(18)));
    let mut file = fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .mode(mode)
        .open(&tmp)
        .await
        .map_err(|_| fail("无法创建临时配置"))?;
    if file.write_all(data).await.is_err()
        || file.sync_all().await.is_err()
        || fs::rename(&tmp, path).await.is_err()
    {
        let _ = fs::remove_file(&tmp).await;
        return Err(fail("无法写入 Nginx 运行配置"));
    }
    Ok(())
}
async fn reload(s: &AppState, requested: bool) -> Result<String, ApiError> {
    let mut parts = s.config.cert_reload_cmd.split_whitespace();
    if !requested {
        return Ok("已保存，未请求重载".into());
    }
    let Some(cmd) = parts.next() else {
        return Ok("配置已保存，未配置 CERT_RELOAD_CMD，请手动重载".into());
    };
    let output = tokio::time::timeout(
        Duration::from_secs(24),
        tokio::process::Command::new(cmd)
            .args(parts)
            .kill_on_drop(true)
            .output(),
    )
    .await;
    if matches!(output,Ok(Ok(o)) if o.status.success()) {
        Ok("Nginx 配置已校验并热重载".into())
    } else {
        Err(fail("Nginx 配置校验或重载失败，请检查服务日志"))
    }
}
type Files = Vec<(PathBuf, Vec<u8>, u32)>;
pub(super) async fn apply(
    s: &AppState,
    tx: sqlx::Transaction<'_, sqlx::MySql>,
    files: Files,
    requested: bool,
) -> Result<String, ApiError> {
    apply_checked(s, tx, files, requested, async { Ok(()) }).await
}
pub(super) async fn apply_checked(
    s: &AppState,
    tx: sqlx::Transaction<'_, sqlx::MySql>,
    files: Files,
    requested: bool,
    verify: impl std::future::Future<Output = Result<(), ApiError>>,
) -> Result<String, ApiError> {
    let mut backup = vec![];

    for (path, _, mode) in &files {
        if path.is_symlink() || path.parent().is_some_and(|p| p.is_symlink()) {
            return Err(bad("配置文件不能为符号链接"));
        }
        let previous = match fs::read(path).await {
            Ok(x) => Some(x),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            Err(_) => return Err(fail("读取原配置失败")),
        };
        backup.push((path.clone(), previous, *mode));
    }
    let result = async {
        for (path, data, mode) in &files {
            write_atomic(path, data, *mode).await?;
        }
        let msg = reload(s, requested).await?;
        verify.await?;
        tx.commit().await?;
        Ok(msg)
    }
    .await;
    if result.is_err() {
        for (path, data, mode) in backup {
            if let Some(bytes) = data {
                write_atomic(&path, &bytes, mode).await?
            } else if path.exists() {
                fs::remove_file(&path)
                    .await
                    .map_err(|_| fail("回滚配置失败"))?
            }
        }
        if reload(s, requested).await.is_err() {
            tracing::error!("Nginx failed to reload after restoring previous configuration")
        }
    }
    result
}

pub(super) fn valid_domain(name: &str) -> bool {
    name.len() <= 253
        && name.split('.').all(|part| {
            !part.is_empty()
                && part.len() <= 63
                && !part.starts_with('-')
                && !part.ends_with('-')
                && part.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
}
fn normalize_ip(input: &str, my_ip: &str) -> Result<String, ApiError> {
    let net = match input.parse::<IpAddr>() {
        Ok(addr) => IpNet::from(addr.to_canonical()),
        Err(_) => input
            .parse::<IpNet>()
            .map_err(|_| bad("请输入有效 IP 地址或 CIDR 网段"))?
            .trunc(),
    };
    if net.prefix_len() == 0
        || my_ip
            .parse::<IpAddr>()
            .is_ok_and(|ip| net.contains(&ip.to_canonical()))
    {
        return Err(bad("不能封禁全部地址或当前访问来源"));
    }
    Ok(if net.prefix_len() == net.max_prefix_len() {
        net.addr().to_string()
    } else {
        net.to_string()
    })
}
fn file(s: &AppState, name: &str, data: String) -> (PathBuf, Vec<u8>, u32) {
    (s.config.cert_dir.join(name), data.into_bytes(), 0o644)
}
fn lines(list: &Value) -> String {
    list.as_array()
        .into_iter()
        .flatten()
        .map(|v| format!("{}\n", val(v)))
        .collect()
}
async fn current(s: &AppState) -> ResultValue {
    let path = s.config.cert_dir.join(RUNTIME_FILE);
    let raw = fs::read_to_string(&path).await.unwrap_or_default();
    let mut overrides = std::collections::HashMap::new();
    for line in raw.lines() {
        if let Some((k, v)) = line.split_once('=') {
            overrides.insert(k.trim(), v.trim().trim_matches(['"', '\'']));
        }
    }
    let mut v = json!({"site_domain":overrides.get("SITE_DOMAIN").copied().unwrap_or(&s.config.site_domain),
 "force_https":overrides.get("FORCE_HTTPS").map_or(enabled("FORCE_HTTPS"),|x|*x=="true"),"enable_hsts":overrides.get("ENABLE_HSTS")==Some(&"true"),
 "block_ip_direct":overrides.get("BLOCK_IP_DIRECT")==Some(&"true"),"client_max_body_mb":overrides.get("CLIENT_MAX_BODY_MB").and_then(|x|x.parse::<i64>().ok()).unwrap_or(20),
 "ip_blacklist":[],"ip_notes":{}});
    update_fields(
        &mut v,
        &kv(s, ADV).await?,
        &[
            "block_ip_direct",
            "enable_hsts",
            "client_max_body_mb",
            "ip_blacklist",
            "ip_notes",
        ],
    );
    Ok(v)
}
async fn active(s: &AppState) -> Result<i64, ApiError> {
    Ok(sqlx::query_scalar("SELECT COUNT(*) FROM ssl_certificates WHERE fullchain_pem IS NOT NULL AND privkey_encrypted IS NOT NULL AND (not_after IS NULL OR not_after>UTC_TIMESTAMP())").fetch_one(&s.db).await?)
}
async fn view(s: &AppState) -> ResultValue {
    let mut v = current(s).await?;
    v.as_object_mut().unwrap().remove("ip_notes");
    let count = active(s).await?;
    let origin = env("RP_ORIGIN");
    let path = s.config.cert_dir.join(RUNTIME_FILE);
    let mut host = val(&v["site_domain"]);
    for prefix in ["www.", "admin.", "blog.", "share.", "exam."] {
        if let Some(rest) = host.strip_prefix(prefix) {
            host = rest;
            break;
        }
    }
    let expected = format!("https://admin.{host}");
    let mismatch = (count > 0 || boolean(&v["force_https"])) && origin.starts_with("http://");
    update_fields(
        &mut v,
        &json!({"active_certs_count":count,"reload_hook_configured":!s.config.cert_reload_cmd.is_empty(),
 "rp_origin":origin,"rp_origin_mismatch":mismatch,"rp_origin_dynamic_active":enabled("FORCE_HTTPS")||path.is_file(),
 "expected_https_origin":expected,"override_path":path}),
        &[
            "active_certs_count",
            "reload_hook_configured",
            "rp_origin",
            "rp_origin_mismatch",
            "rp_origin_dynamic_active",
            "expected_https_origin",
            "override_path",
        ],
    );
    Ok(v)
}
async fn config(_: AuthUser, State(s): State<Shared>) -> ResultJson {
    Ok(ok(view(&s).await?))
}
async fn set_config(
    u: AuthUser,
    State(s): State<Shared>,
    client: Client,
    Json(input): Json<Value>,
) -> ResultJson {
    let _guard = LOCK.lock().await;
    let domain = required(&input["site_domain"], 255)?.to_ascii_lowercase();
    let host = if let Some((host, p)) = domain.split_once(':') {
        if p.parse::<u16>().unwrap_or_default() == 0 {
            return Err(bad("端口不正确"));
        }
        host
    } else {
        &domain
    };
    if !valid_domain(host) {
        return Err(bad("站点域名格式无效"));
    }
    let force = boolean(&input["force_https"]);
    if force && active(&s).await? == 0 {
        return Err(bad("请先签发或上传有效证书"));
    }
    let mut data = current(&s).await?;
    update_fields(
        &mut data,
        &input,
        &["block_ip_direct", "enable_hsts", "client_max_body_mb"],
    );
    let size = range(&data["client_max_body_mb"], 1, 1024)?;
    let client = client.ip;
    if let Some(items) = input.get("ip_blacklist") {
        let mut list = vec![];
        for item in items.as_array().ok_or_else(|| bad("黑名单应为数组"))? {
            if val(item).is_empty() {
                continue;
            }
            let addr = normalize_ip(val(item), &client)?;
            if !list.contains(&addr) {
                list.push(addr)
            }
        }
        if let Some(notes) = data["ip_notes"].as_object_mut() {
            notes.retain(|key, _| list.contains(key))
        }
        data["ip_blacklist"] = json!(list);
    }
    let raw=format!("SITE_DOMAIN={domain}\nFORCE_HTTPS={force}\nBLOCK_IP_DIRECT={}\nENABLE_HSTS={}\nCLIENT_MAX_BODY_MB={size}\n",boolean(&data["block_ip_direct"]),boolean(&data["enable_hsts"]));
    let mut tx = s.db.begin().await?;
    data.as_object_mut().unwrap().remove("site_domain");
    data.as_object_mut().unwrap().remove("force_https");
    set_kv(&mut tx, ADV, &data).await?;
    let proxies = proxy_file(&s, &mut tx).await?;
    let msg = apply(
        &s,
        tx,
        vec![
            file(&s, RUNTIME_FILE, raw),
            file(&s, IP_FILE, lines(&data["ip_blacklist"])),
            proxies,
        ],
        true,
    )
    .await?;
    audit(
        &s,
        "ssl",
        "runtime_tls_update",
        &u.username,
        &client,
        &domain,
        &msg,
    )
    .await;
    let mut result = view(&s).await?;
    result["reload_message"] = json!(msg);
    Ok(ok(result))
}
async fn policy(s: &AppState) -> ResultValue {
    let mut v = json!({"requests_per_minute":20,"burst":10,"failure_limit":5,"window_minutes":10,"ban_minutes":15});
    update_fields(
        &mut v,
        &kv(s, POLICY).await?,
        &[
            "requests_per_minute",
            "burst",
            "failure_limit",
            "window_minutes",
            "ban_minutes",
        ],
    );
    Ok(v)
}
async fn protection(_: AuthUser, State(s): State<Shared>) -> ResultJson {
    let rows=sqlx::query("SELECT ip_address,reason,blocked_at,expires_at FROM login_ip_windows WHERE blocked_at IS NOT NULL AND expires_at>UTC_TIMESTAMP() ORDER BY expires_at").fetch_all(&s.db).await?;
    let mut bans = vec![];
    for r in rows {
        let until: NaiveDateTime = r.try_get("expires_at")?;
        let v = row_json(&r)?;
        bans.push(json!({"kind":"auto","ip":v["ip_address"],"reason":v["reason"],"blocked_at":v["blocked_at"],"until":v["expires_at"],"remaining":(until.and_utc().timestamp()-Utc::now().timestamp()).max(0)}));
    }
    let v = current(&s).await?;
    for addr in v["ip_blacklist"].as_array().into_iter().flatten().map(val) {
        let note = &v["ip_notes"][addr];
        bans.push(json!({"kind":"manual","ip":addr,"reason":note["reason"].as_str().filter(|s|!s.is_empty()).unwrap_or("管理员手动加入 Nginx 黑名单"),"blocked_at":note["at"],"until":null,"remaining":null}));
    }
    Ok(ok(
        json!({"rules":policy(&s).await?,"bans":bans,"reload_enabled":!s.config.cert_reload_cmd.is_empty()}),
    ))
}
async fn set_policy(
    u: AuthUser,
    State(s): State<Shared>,
    client: Client,
    Json(rule): Json<Value>,
) -> ResultJson {
    if rule.as_object().map(|m| m.len()) != Some(5) {
        return Err(bad("请提交完整的保护规则"));
    }
    for (k, min, max) in [
        ("requests_per_minute", 2, 120),
        ("burst", 2, 30),
        ("failure_limit", 2, 30),
        ("window_minutes", 1, 1440),
        ("ban_minutes", 1, 10080),
    ] {
        range(&rule[k], min, max)?;
    }
    let _guard = LOCK.lock().await;
    let old = policy(&s).await?;
    let mut tx = s.db.begin().await?;
    set_kv(&mut tx, POLICY, &rule).await?;
    if rule["failure_limit"] != old["failure_limit"]
        || rule["window_minutes"] != old["window_minutes"]
    {
        sqlx::query("DELETE FROM login_ip_windows WHERE blocked_at IS NULL")
            .execute(&mut *tx)
            .await?;
    }
    if rule["burst"] != old["burst"] || rule["requests_per_minute"] != old["requests_per_minute"] {
        sqlx::query("DELETE FROM login_rate_buckets")
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    audit(
        &s,
        "ops",
        "login_policy_update",
        &u.username,
        &client.ip,
        "",
        &rule.to_string(),
    )
    .await;
    Ok(ok(rule))
}
async fn ban(
    u: AuthUser,
    State(s): State<Shared>,
    client: Client,
    Json(v): Json<Value>,
) -> ResultJson {
    manual(&s, &u.username, &client.ip, v, false).await
}
async fn unban(
    u: AuthUser,
    State(s): State<Shared>,
    client: Client,
    Json(v): Json<Value>,
) -> ResultJson {
    if v["kind"] == "manual" {
        return manual(&s, &u.username, &client.ip, v, true).await;
    }
    if v["kind"] != "auto" {
        return Err(bad("无效的封禁类别"));
    }
    let target = val(&v["ip"])
        .parse::<IpAddr>()
        .map_err(|_| bad("地址格式错误"))?
        .to_string();
    if sqlx::query("DELETE FROM login_ip_windows WHERE ip_address=? AND blocked_at IS NOT NULL")
        .bind(&target)
        .execute(&s.db)
        .await?
        .rows_affected()
        == 0
    {
        return Err(missing());
    }
    audit(
        &s,
        "ops",
        "login_ip_unban",
        &u.username,
        &client.ip,
        &target,
        "手动解除登录临时封禁",
    )
    .await;
    Ok(ok(json!({"ip":target})))
}
async fn manual(s: &AppState, user: &str, client: &str, v: Value, remove: bool) -> ResultJson {
    let _guard = LOCK.lock().await;
    let target = normalize_ip(val(&v["ip"]), if remove { "" } else { client })?;
    let mut data = current(s).await?;
    let items = data["ip_blacklist"]
        .as_array_mut()
        .ok_or_else(|| fail("黑名单格式不正确"))?;
    let already = items.contains(&json!(target));
    if remove && !already {
        return Err(missing());
    }
    let reason = val(&v["reason"]).chars().take(120).collect::<String>();
    let mut msg = String::new();
    if remove || !already {
        if remove {
            items.retain(|n| n != &target);
            if let Some(map) = data["ip_notes"].as_object_mut() {
                map.remove(&target);
            }
        } else {
            items.push(json!(target));
            data["ip_notes"][&target] = json!({"at":Utc::now(),"reason":reason});
        }
        let mut tx = s.db.begin().await?;
        set_kv(&mut tx, ADV, &data).await?;
        msg = apply(
            s,
            tx,
            vec![file(s, IP_FILE, lines(&data["ip_blacklist"]))],
            true,
        )
        .await?;
        audit(
            s,
            "ops",
            if remove { "ip_unban" } else { "ip_ban" },
            user,
            client,
            &target,
            &reason,
        )
        .await;
    }
    Ok(ok(
        json!({"ip":target,"already_banned":already,"total_banned":data["ip_blacklist"].as_array().unwrap().len(),"reload_message":msg}),
    ))
}

fn proxy_target(input: &str) -> Result<&str, ApiError> {
    let addr = input.trim().trim_end_matches('/');
    validate_url(addr)?;
    if addr.len() > 500
        || addr
            .bytes()
            .any(|c| !c.is_ascii_graphic() || b"|;'\"$#{}\\".contains(&c))
    {
        return Err(bad("代理地址含非法字符"));
    }
    Ok(addr)
}
async fn proxy_file(
    s: &AppState,
    conn: &mut sqlx::MySqlConnection,
) -> Result<(PathBuf, Vec<u8>, u32), ApiError> {
    let rules=sqlx::query("SELECT domain, upstream_url, websocket,client_max_body_mb,require_auth FROM ops_proxy_rules WHERE enabled=1 ORDER BY id").fetch_all(conn).await?;
    let mut out = String::new();
    for r in rules {
        let v = row_json(&r)?;
        let domain = val(&v["domain"]);
        if !valid_domain(domain) {
            return Err(bad("域名无效"));
        }
        out.push_str(&format!(
            "{}|{}|{}|{}|{}\n",
            domain,
            proxy_target(val(&v["upstream_url"]))?,
            u8::from(boolean(&v["websocket"])),
            num(&v["client_max_body_mb"]),
            u8::from(boolean(&v["require_auth"]))
        ));
    }
    Ok(file(s, PROXY_FILE, out))
}
async fn proxies(_: AuthUser, State(s): State<Shared>) -> ResultJson {
    Ok(ok(sqlx::query(
        "SELECT * FROM ops_proxy_rules ORDER BY id DESC",
    )
    .fetch_all(&s.db)
    .await?
    .iter()
    .map(row_json)
    .collect::<Result<Vec<_>, _>>()?))
}
async fn create_proxy(
    u: AuthUser,
    State(s): State<Shared>,
    client: Client,
    Json(v): Json<Value>,
) -> Result<(axum::http::StatusCode, Json<Value>), ApiError> {
    Ok((
        axum::http::StatusCode::CREATED,
        save_proxy(&s, &u.username, &client.ip, None, v).await?,
    ))
}
async fn edit_proxy(
    u: AuthUser,
    State(s): State<Shared>,
    client: Client,
    Path(id): Path<i64>,
    Json(v): Json<Value>,
) -> ResultJson {
    save_proxy(&s, &u.username, &client.ip, Some(id), v).await
}
async fn delete_proxy(
    u: AuthUser,
    State(s): State<Shared>,
    client: Client,
    Path(id): Path<i64>,
) -> ResultJson {
    let _guard = LOCK.lock().await;
    let mut tx = s.db.begin().await?;
    let domain: String =
        sqlx::query_scalar("SELECT domain FROM ops_proxy_rules WHERE id=? FOR UPDATE")
            .bind(id)
            .fetch_optional(&mut *tx)
            .await?
            .ok_or_else(missing)?;
    sqlx::query("DELETE FROM ops_proxy_rules WHERE id=?")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    let file = proxy_file(&s, &mut tx).await?;
    let msg = apply(&s, tx, vec![file], true).await?;
    audit(
        &s,
        "ssl",
        "proxy_rule_delete",
        &u.username,
        &client.ip,
        &domain,
        &msg,
    )
    .await;
    Ok(ok(
        json!({"deleted_id":id,"domain":domain,"reload_message":msg}),
    ))
}
async fn save_proxy(
    s: &AppState,
    user: &str,
    ip: &str,
    id: Option<i64>,
    input: Value,
) -> ResultJson {
    let _guard = LOCK.lock().await;
    let mut tx = s.db.begin().await?;
    let mut v = if let Some(id) = id {
        row_json(
            &sqlx::query("SELECT * FROM ops_proxy_rules WHERE id=? FOR UPDATE")
                .bind(id)
                .fetch_optional(&mut *tx)
                .await?
                .ok_or_else(missing)?,
        )?
    } else {
        json!({"enabled":true,"websocket":true,"require_auth":false,"client_max_body_mb":50})
    };
    update_fields(
        &mut v,
        &input,
        &[
            "domain",
            "name",
            "upstream_url",
            "client_max_body_mb",
            "enabled",
            "websocket",
            "require_auth",
            "health_check_path",
            "remark",
        ],
    );
    let domain = required(&v["domain"], 253)?.to_ascii_lowercase();
    crate::git_backup::reserve(s, Some(&domain))?;
    if !valid_domain(&domain) {
        return Err(bad("域名无效"));
    }
    let name = required(&v["name"], 80)?;
    let url = proxy_target(val(&v["upstream_url"]))?;
    let mut check = val(&v["health_check_path"]).to_string();
    if !check.is_empty() && !check.starts_with('/') {
        check.insert(0, '/')
    }
    let remark = val(&v["remark"]);
    if check.len() > 120 || remark.chars().count() > 255 {
        return Err(bad("探测路径或备注过长"));
    }
    let size = range(&v["client_max_body_mb"], 1, 2048)?;
    let creating = id.is_none();
    let stmt = if creating {
        "INSERT INTO ops_proxy_rules(name,domain,upstream_url,enabled,websocket,client_max_body_mb,require_auth,health_check_path,remark,health_status,created_at,updated_at) VALUES(?,?,?,?,?,?,?,?,?,'unknown',UTC_TIMESTAMP(),UTC_TIMESTAMP())"
    } else {
        "UPDATE ops_proxy_rules SET name=?,domain=?,upstream_url=?,enabled=?,websocket=?,client_max_body_mb=?,require_auth=?,health_check_path=?,remark=?,updated_at=UTC_TIMESTAMP() WHERE id=?"
    };
    let mut q = sqlx::query(stmt)
        .bind(name)
        .bind(&domain)
        .bind(url)
        .bind(boolean(&v["enabled"]))
        .bind(boolean(&v["websocket"]))
        .bind(size)
        .bind(boolean(&v["require_auth"]))
        .bind(check)
        .bind(remark);
    if let Some(id) = id {
        q = q.bind(id)
    }
    let result = q.execute(&mut *tx).await?;
    let id = id.unwrap_or(result.last_insert_id() as i64);
    let file = proxy_file(s, &mut tx).await?;
    let msg = apply(s, tx, vec![file], true).await?;
    audit(
        s,
        "ssl",
        if creating {
            "proxy_rule_create"
        } else {
            "proxy_rule_update"
        },
        user,
        ip,
        &domain,
        &msg,
    )
    .await;
    let mut out = row_json(
        &sqlx::query("SELECT * FROM ops_proxy_rules WHERE id=?")
            .bind(id)
            .fetch_one(&s.db)
            .await?,
    )?;
    out["reload_message"] = json!(msg);
    Ok(ok(out))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn network_boundaries() {
        assert!(normalize_ip("10.0.0.0/8", "10.1.2.3").is_err());
        assert!(normalize_ip("::/0", "127.0.0.1").is_err());
        assert_eq!(normalize_ip("10.1.2.3/16", "").unwrap(), "10.1.0.0/16");
        assert!(proxy_target("http://localhost:7800;return").is_err());
        assert!(proxy_target("https://admin:pass@site.test").is_err());
        assert!(!valid_domain("bad.test\nx"));
    }
}
