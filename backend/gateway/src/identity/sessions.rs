use super::*;

pub(super) fn cookie(
    state: &AppState,
    response: &mut Response,
    token: &str,
    age: i64,
) -> Result<()> {
    response
        .headers_mut()
        .insert(header::SET_COOKIE, session_cookie(state, token, age)?);
    Ok(())
}

pub(super) async fn issue(
    state: &Arc<AppState>,
    mut tx: Tx<'_>,
    user: User,
    client: Client,
    method: &str,
) -> Result {
    let token = random_token();
    let lifetime = Duration::days(
        state
            .config
            .session_expire_days
            .min(state.config.session_max_age_days),
    );
    let now = Utc::now().naive_utc();
    reset_failures(&mut tx, user.id).await?;
    sqlx::query("INSERT INTO sessions(user_id,token_hash,expires_at,created_at,last_seen_at,ip_address,user_agent) VALUES(?,?,?,?,?,?,?)")
        .bind(user.id).bind(sha256_hex(&token)).bind(now+lifetime).bind(now).bind(now).bind(&client.ip).bind(&client.agent)
        .execute(&mut *tx).await.map_err(db)?;
    sqlx::query("DELETE FROM login_ip_windows WHERE ip_address=?")
        .bind(&client.ip)
        .execute(&mut *tx)
        .await
        .map_err(db)?;
    let mut data =
        json!({"status":"authenticated","username":user.username,"display_name":user.display_name});
    if method == "setup" {
        data = json!({"id":user.id,"username":user.username,"display_name":user.display_name,"next_step":"register_passkey"})
    } else {
        if method == "恢复码" {
            let left: i64 = sqlx::query_scalar(
                "SELECT COUNT(*) FROM recovery_codes WHERE user_id=? AND NOT used",
            )
            .bind(user.id)
            .fetch_one(&mut *tx)
            .await
            .map_err(db)?;
            data["recovery_codes_remaining"] = json!(left);
        }
        let action = if method == "密码" {
            "password_login_success"
        } else {
            "login_success"
        };
        audit(
            &mut tx,
            &client,
            action,
            "info",
            &user.username,
            "admin",
            &format!("{method}登录成功"),
        )
        .await?;
    }
    let mut response = private_response(data);
    if method == "setup" {
        *response.status_mut() = StatusCode::CREATED
    }
    cookie(state, &mut response, &token, lifetime.num_seconds())?;
    tx.commit().await.map_err(db)?;
    if method != "setup" {
        let state = state.clone();
        let method = method.to_owned();
        tokio::spawn(async move {
            if let Err(e) = notify(&state, &user, &client, &method).await {
                tracing::warn!("login notification failed: {e:?}");
            }
        });
    }
    Ok(response)
}

async fn notify(state: &AppState, user: &User, client: &Client, method: &str) -> Result<()> {
    let ua: String = client.agent.chars().take(120).collect();
    let fp = sha256_hex(&format!("{}|{ua}", client.ip))[..16].to_owned();
    let mut tx = state.db.begin().await.map_err(db)?;
    sqlx::query("INSERT INTO ops_kv_state(`key`,value_json,updated_at) VALUES ('known_login_devices','{}',UTC_TIMESTAMP()) ON DUPLICATE KEY UPDATE `key`=`key`")
        .execute(&mut *tx).await.map_err(db)?;
    let raw: String = sqlx::query_scalar(
        "SELECT value_json FROM ops_kv_state WHERE `key`='known_login_devices' FOR UPDATE",
    )
    .fetch_one(&mut *tx)
    .await
    .map_err(db)?;
    let mut known: Vec<String> = serde_json::from_str::<Value>(&raw)
        .ok()
        .and_then(|mut v| serde_json::from_value(v["fps"].take()).ok())
        .unwrap_or_default();
    if known.contains(&fp) {
        return Ok(());
    }
    let first = known.is_empty();
    known.push(fp.clone());
    let recent = &known[known.len().saturating_sub(30)..];
    sqlx::query("UPDATE ops_kv_state SET value_json=?,updated_at=UTC_TIMESTAMP() WHERE `key`='known_login_devices'")
        .bind(json!({"fps":recent}).to_string()).execute(&mut *tx).await.map_err(db)?;
    tx.commit().await.map_err(db)?;
    if first {
        return Ok(());
    }
    let enabled: Option<bool> = sqlx::query_scalar(
        "SELECT alert_login_new_device FROM ops_alert_configs WHERE enabled LIMIT 1",
    )
    .fetch_optional(&state.db)
    .await
    .map_err(db)?;
    if enabled == Some(true) {
        crate::operations::alert(state,&format!("auth:new_device:{fp}"),&format!("新设备登录提醒（{method}）"),
            &format!("账号：{}\n登录方式：{method}\n来源 IP：{}\n浏览器或设备：{ua}\n如非本人操作，请前往安全设置下线异常设备并修改密码。",user.username,client.ip)).await;
    }
    Ok(())
}

#[derive(sqlx::FromRow)]
struct Session {
    id: i64,
    token_hash: String,
    ip_address: Option<String>,
    user_agent: Option<String>,
    created_at: NaiveDateTime,
    last_seen_at: Option<NaiveDateTime>,
    expires_at: NaiveDateTime,
}

pub(super) async fn list(State(state): App, user: AuthUser, client: Client) -> Result {
    let hash = client.current_hash()?;
    let sessions:Vec<Session>=sqlx::query_as("SELECT id,token_hash,ip_address,user_agent,created_at,last_seen_at,expires_at FROM sessions WHERE user_id=? AND expires_at>UTC_TIMESTAMP() AND created_at>? ORDER BY created_at DESC,id DESC")
        .bind(user.id).bind(Utc::now().naive_utc()-Duration::days(state.config.session_max_age_days)).fetch_all(&state.db).await.map_err(db)?;
    let items:Vec<Value>=sessions.into_iter().map(|s|{
        let current=s.token_hash==hash;
        let mut v=json!({"id":s.id,"current":current,"ip_address":s.ip_address,"user_agent":s.user_agent,"created_at":to_iso8601(s.created_at),"last_seen_at":to_iso8601_opt(s.last_seen_at),"expires_at":to_iso8601(s.expires_at)});
        if current {v["current_ip_address"]=json!(client.ip)}
        v
    }).collect();
    Ok(private_response(json!({"items":items})))
}

pub(super) async fn revoke(
    State(state): App,
    user: AuthUser,
    client: Client,
    Path(id): Path<i64>,
) -> Result {
    let mut tx = state.db.begin().await.map_err(db)?;
    locked_user(&mut tx, Some((&user, &client))).await?;
    let n = sqlx::query("DELETE FROM sessions WHERE user_id=? AND id=? AND token_hash<>?")
        .bind(user.id)
        .bind(id)
        .bind(client.current_hash()?)
        .execute(&mut *tx)
        .await
        .map_err(db)?
        .rows_affected();
    if n == 0 {
        let current: Option<i64> =
            sqlx::query_scalar("SELECT id FROM sessions WHERE user_id=? AND token_hash=?")
                .bind(user.id)
                .bind(client.current_hash()?)
                .fetch_optional(&mut *tx)
                .await
                .map_err(db)?;
        return Err(if current == Some(id) {
            err(20013, "不能撤销当前设备，请直接退出登录")
        } else {
            err(20012, "该设备已不在登录状态")
        });
    }
    audit(
        &mut tx,
        &client,
        "session_revoke",
        "warning",
        &user.username,
        &id.to_string(),
        "下线指定设备",
    )
    .await?;
    tx.commit().await.map_err(db)?;
    Ok(private_response(Value::Null))
}

pub(super) async fn delete_others(tx: &mut Tx<'_>, client: &Client, uid: i64) -> Result<u64> {
    Ok(
        sqlx::query("DELETE FROM sessions WHERE user_id=? AND token_hash<>?")
            .bind(uid)
            .bind(client.current_hash()?)
            .execute(&mut **tx)
            .await
            .map_err(db)?
            .rows_affected(),
    )
}
pub(super) async fn revoke_others(State(state): App, user: AuthUser, client: Client) -> Result {
    let mut tx = state.db.begin().await.map_err(db)?;
    locked_user(&mut tx, Some((&user, &client))).await?;
    let revoked = delete_others(&mut tx, &client, user.id).await?;
    audit(
        &mut tx,
        &client,
        "sessions_revoke_others",
        "warning",
        &user.username,
        "sessions",
        &format!("下线其他设备会话 {revoked} 个"),
    )
    .await?;
    tx.commit().await.map_err(db)?;
    Ok(private_response(json!({"revoked":revoked})))
}
