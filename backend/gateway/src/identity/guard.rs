use super::*;
use std::net::Ipv4Addr;

pub(super) fn address(peer: Option<IpAddr>, headers: &HeaderMap, allow: &str) -> IpAddr {
    let Some(peer) = peer else {
        return Ipv4Addr::LOCALHOST.into();
    };
    let trusted = allow.split(',').map(str::trim).any(|s| {
        s == "*"
            || s.parse::<IpAddr>()
                .is_ok_and(|ip| ip.to_canonical() == peer)
            || s.parse::<ipnet::IpNet>()
                .is_ok_and(|net| net.contains(&peer))
    });
    if trusted {
        // 网关前的 Nginx 覆写 X-Real-IP，拒绝使用未经规范化的 XFF 列表。
        if let Some(ip) = headers
            .get("x-real-ip")
            .and_then(|v| v.to_str().ok())
            .and_then(|s| s.parse::<IpAddr>().ok())
        {
            return ip.to_canonical();
        }
    }
    peer
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Policy {
    failure_limit: i32,
    window_minutes: i64,
    ban_minutes: i64,
    requests_per_minute: i64,
    burst: i64,
}
impl Policy {
    async fn read(tx: &mut Tx<'_>) -> Result<Self> {
        let raw: Option<String> = sqlx::query_scalar(
            "SELECT value_json FROM ops_kv_state WHERE `key`='auth_ip_policy_v1'",
        )
        .fetch_optional(&mut **tx)
        .await
        .map_err(db)?;
        Ok(raw
            .and_then(|s| serde_json::from_str::<Self>(&s).ok())
            .filter(|r| {
                (2..=120).contains(&r.requests_per_minute)
                    && (2..=30).contains(&r.burst)
                    && (2..=30).contains(&r.failure_limit)
                    && (1..=1440).contains(&r.window_minutes)
                    && (1..=10080).contains(&r.ban_minutes)
            })
            .unwrap_or(Self {
                failure_limit: 5,
                window_minutes: 10,
                ban_minutes: 15,
                requests_per_minute: 20,
                burst: 10,
            }))
    }
}

// 五个认证入口共享漏桶。Passkey 可用于从密码锁定中恢复，仍计入请求限流。
pub(super) async fn limit(state: &AppState, client: &Client, check_ban: bool) -> Result<()> {
    let mut tx = state.db.begin().await.map_err(db)?;
    let policy = Policy::read(&mut tx).await?;
    sqlx::query("INSERT INTO login_rate_buckets(ip_address,next_ms) VALUES (?,0) ON DUPLICATE KEY UPDATE next_ms=next_ms")
        .bind(&client.ip).execute(&mut *tx).await.map_err(db)?;
    let next: i64 =
        sqlx::query_scalar("SELECT next_ms FROM login_rate_buckets WHERE ip_address=? FOR UPDATE")
            .bind(&client.ip)
            .fetch_one(&mut *tx)
            .await
            .map_err(db)?;
    let now = Utc::now().timestamp_millis();
    let step = (60000 + policy.requests_per_minute - 1) / policy.requests_per_minute;
    let delay = next - now - step * policy.burst;
    if delay > 0 {
        return Err(err(
            10004,
            format!("登录请求过于频繁，请在 {} 秒后重试", (delay + 999) / 1000),
        ));
    }
    sqlx::query("UPDATE login_rate_buckets SET next_ms=? WHERE ip_address=?")
        .bind(next.max(now) + step)
        .bind(&client.ip)
        .execute(&mut *tx)
        .await
        .map_err(db)?;
    tx.commit().await.map_err(db)?;
    if check_ban {
        ensure_allowed(&state.db, client).await?;
    }
    Ok(())
}

// 登录计算结束后可在已有事务中复核新产生的封禁，不重复扣减请求额度。
pub(super) async fn ensure_allowed<'a>(
    executor: impl sqlx::Executor<'a, Database = MySql>,
    client: &Client,
) -> Result<()> {
    let until: Option<NaiveDateTime> = sqlx::query_scalar(
        "SELECT expires_at FROM login_ip_windows WHERE ip_address=?
         AND blocked_at IS NOT NULL AND expires_at>UTC_TIMESTAMP()",
    )
    .bind(&client.ip)
    .fetch_optional(executor)
    .await
    .map_err(db)?;
    if let Some(until) = until {
        let left = (until - Utc::now().naive_utc()).num_seconds() + 1;
        return Err(err(
            20009,
            format!("此 IP 的密码登录已临时暂停，请在 {left} 秒后重试或使用 Passkey"),
        ));
    }
    Ok(())
}

async fn record(tx: &mut Tx<'_>, user: &User, source: Option<&Client>, code: i32) -> Result<()> {
    let failures = user.failed_login_count.saturating_add(1);
    let now = Utc::now().naive_utc();
    let lock =
        (failures >= 5).then(|| now + Duration::seconds((30i64 << (failures - 5).min(5)).min(900)));
    sqlx::query("UPDATE users SET failed_login_count=?,locked_until=? WHERE id=?")
        .bind(failures)
        .bind(lock)
        .bind(user.id)
        .execute(&mut **tx)
        .await
        .map_err(db)?;
    let Some(client) = source else { return Ok(()) };
    let reason = match code {
        20007 => "密码错误",
        20003 => "恢复码无效",
        _ => "动态码验证失败",
    };
    if code == 20007 {
        audit(
            tx,
            client,
            "password_login_failed",
            "warning",
            "",
            "admin",
            reason,
        )
        .await?;
    }
    let cfg = Policy::read(tx).await?;
    let expires = now + Duration::minutes(cfg.window_minutes);
    sqlx::query("INSERT INTO login_ip_windows(ip_address,failures,expires_at) VALUES(?,0,?) ON DUPLICATE KEY UPDATE failures=failures")
        .bind(&client.ip).bind(expires).execute(&mut **tx).await.map_err(db)?;
    let (mut count,mut until,blocked):(i32,NaiveDateTime,Option<NaiveDateTime>)=
        sqlx::query_as("SELECT failures,expires_at,blocked_at FROM login_ip_windows WHERE ip_address=? FOR UPDATE")
        .bind(&client.ip).fetch_one(&mut **tx).await.map_err(db)?;
    if until <= now {
        count = 0;
        until = expires
    } else if blocked.is_some() {
        return Ok(());
    }
    count = count.saturating_add(1);
    let mut msg = None;
    if count >= cfg.failure_limit {
        until = now + Duration::minutes(cfg.ban_minutes);
        let note = format!(
            "{} 分钟内验证失败 {} 次，最后一次为{}",
            cfg.window_minutes, count, reason
        );
        audit(
            tx,
            client,
            "ip_auto_ban",
            "warning",
            "",
            &client.ip,
            &format!("{note}，暂停 {} 分钟", cfg.ban_minutes),
        )
        .await?;
        msg = Some(note);
    }
    sqlx::query("UPDATE login_ip_windows SET failures=?,expires_at=?,blocked_at=?,reason=? WHERE ip_address=?")
        .bind(count).bind(until).bind(msg.as_ref().map(|_|now)).bind(msg).bind(&client.ip)
        .execute(&mut **tx).await.map_err(db)?;
    Ok(())
}

pub(super) async fn failure(
    mut tx: Tx<'_>,
    user: &User,
    source: Option<&Client>,
    code: i32,
    msg: &str,
) -> ApiError {
    if let Err(e) = record(&mut tx, user, source, code).await {
        return e;
    }
    if let Err(e) = tx.commit().await {
        return db(e);
    }
    err(code, msg)
}

#[test]
fn only_trusted_peer_can_supply_address() {
    let mut headers = HeaderMap::new();
    headers.insert("x-real-ip", "::ffff:192.0.2.8".parse().unwrap());
    let peer = "10.0.0.1".parse().unwrap();
    assert_eq!(address(Some(peer), &headers, "127.0.0.1"), peer);
    assert_eq!(
        address(Some(peer), &headers, "10.0.0.0/8").to_string(),
        "192.0.2.8"
    );
}
