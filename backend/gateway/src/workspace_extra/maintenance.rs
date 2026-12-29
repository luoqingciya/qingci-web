use super::*;
use sqlx::{Connection, MySqlConnection};

async fn settings(state: &AppState) -> Result<(i64, u32)> {
    let cfg = operations::runtime(state).await?;
    Ok((
        cfg["db_maintenance_interval_hours"]
            .as_i64()
            .unwrap_or(6)
            .clamp(0, 168),
        cfg["snapshot_retain_days"]
            .as_i64()
            .unwrap_or(30)
            .clamp(1, 365) as u32,
    ))
}

async fn previous(state: &AppState) -> Result<Value> {
    let raw: Option<String> = sqlx::query_scalar(
        "SELECT value_json FROM ops_kv_state WHERE `key`='maintenance_last_run'",
    )
    .fetch_optional(&state.db)
    .await?;
    Ok(raw
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or(Value::Null))
}

pub(super) async fn status(_: AuthUser, State(state): App) -> Result {
    let (hours, _) = settings(&state).await?;
    let (count, rows, data, index, free): (i64, i64, i64, i64, i64) = sqlx::query_as(
        "SELECT COUNT(*),
        CAST(COALESCE(SUM(TABLE_ROWS),0) AS SIGNED),CAST(COALESCE(SUM(DATA_LENGTH),0) AS SIGNED),
        CAST(COALESCE(SUM(INDEX_LENGTH),0) AS SIGNED),CAST(COALESCE(SUM(DATA_FREE),0) AS SIGNED)
        FROM information_schema.TABLES WHERE TABLE_SCHEMA=DATABASE() AND TABLE_TYPE='BASE TABLE'",
    )
    .fetch_one(&state.db)
    .await?;
    let last = previous(&state).await?;
    Ok(private_response(
        json!({"enabled":hours>0,"interval_hours":hours,"table_count":count,"total_rows":rows,
        "data_bytes":data,"index_bytes":index,"free_bytes":free,"last_run":last}),
    ))
}

pub(super) async fn run(_: AuthUser, State(state): App) -> Result {
    let job = operations::Job::Maintenance;
    let slot = job.reserve()?;
    crate::background::spawn_write(async move {
        let _slot = slot;
        let report = run_maintenance(&state, false).await;
        if !report.as_ref().is_ok_and(|v| v["skipped"] == true) {
            let detail = report
                .as_ref()
                .ok()
                .map(|v| format!("已分析 {} 张表", v["analyzed_tables"]));
            job.record(&state, false, detail.as_deref()).await;
        }
        Ok(private_response(report?))
    })
    .await
    .map_err(|_| ApiError::internal("维护任务中断"))?
}

pub(crate) async fn run_maintenance(state: &AppState, automatic: bool) -> Result<Value> {
    run_once(state, if automatic { "auto" } else { "manual" }, false).await
}

pub async fn maintain(state: &AppState, dry_run: bool) -> Result<Value> {
    run_once(state, "cli", dry_run).await
}

async fn run_once(state: &AppState, trigger: &str, dry_run: bool) -> Result<Value> {
    let (hours, retention) = settings(state).await?;
    // Disabled maintenance must not open a dedicated MySQL connection on every poll.
    if trigger == "auto" && hours == 0 {
        return Ok(json!({"skipped":true,"reason":"未到巡检时间"}));
    }
    // 专用连接持有 MySQL 命名锁。任务被中止时连接直接关闭，锁不会随池连接泄漏。
    let mut conn = MySqlConnection::connect(&state.config.database_url).await?;
    let lock: Option<i64> = sqlx::query_scalar("SELECT GET_LOCK('qingci_db_maintenance',0)")
        .fetch_one(&mut conn)
        .await?;
    if lock != Some(1) {
        return Ok(json!({"skipped":true,"reason":"已有规整任务正在执行"}));
    }
    let now = Utc::now();
    if trigger == "auto" {
        let prev = previous(state).await?;
        let last = prev["ran_at"]
            .as_str()
            .and_then(|v| chrono::DateTime::parse_from_rfc3339(v).ok());
        if last.is_some_and(|ts| ts + Duration::hours(hours) > now) {
            return Ok(json!({"skipped":true,"reason":"未到巡检时间"}));
        }
    }
    // Purging orphan files must not race a backup or restore of the uploads tree.
    let _guard = match crate::backup::lock() {
        Ok(guard) => guard,
        Err(_) if trigger == "auto" => {
            return Ok(json!({"skipped":true,"reason":"备份或恢复任务正在执行"}))
        }
        Err(err) => return Err(err),
    };
    let audit_days: Option<i32> =
        sqlx::query_scalar("SELECT audit_retain_days FROM ops_alert_configs ORDER BY id LIMIT 1")
            .fetch_optional(&mut conn)
            .await?;
    let days = i64::from(audit_days.unwrap_or(90).clamp(7, 36500));
    let mut result = json!({"skipped":false,"ran_at":to_iso8601(now.naive_utc()),"trigger":trigger,"dry_run":dry_run});
    let mut tx = conn.begin().await?;
    for (item, table, cond) in [
        (
            "expired_sessions",
            "sessions",
            format!(
                "expires_at<=UTC_TIMESTAMP() OR created_at<=UTC_TIMESTAMP()-INTERVAL {} DAY",
                state.config.session_max_age_days
            ),
        ),
        (
            "expired_pending_tokens",
            "pending_2fa_tokens",
            "expires_at<=UTC_TIMESTAMP()".into(),
        ),
        (
            "expired_passkey_challenges",
            "passkey_challenges",
            "expires_at<=UTC_TIMESTAMP()".into(),
        ),
        (
            "purged_ip_windows",
            "login_ip_windows",
            "expires_at<=UTC_TIMESTAMP()".into(),
        ),
        (
            "purged_rate_buckets",
            "login_rate_buckets",
            format!("next_ms<={}", now.timestamp_millis()),
        ),
        (
            "purged_audit_logs",
            "ops_audit_logs",
            format!("created_at<UTC_TIMESTAMP()-INTERVAL {days} DAY"),
        ),
        (
            "purged_alert_history",
            "ops_alert_history",
            format!("created_at<UTC_TIMESTAMP()-INTERVAL {days} DAY"),
        ),
    ] {
        result[item] = if dry_run {
            let count: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
                "SELECT COUNT(*) FROM {table} WHERE {cond}"
            )))
            .fetch_one(&mut *tx)
            .await?;
            json!(count)
        } else {
            json!(sqlx::query(sqlx::AssertSqlSafe(format!(
                "DELETE FROM {table} WHERE {cond}"
            )))
            .execute(&mut *tx)
            .await?
            .rows_affected())
        }
    }
    tx.commit().await?;
    let orphans = purge_orphans(state, dry_run).await?;
    result["purged_orphan_files"] = orphans["removed"].clone();
    result["orphan_candidates"] = orphans["orphans"].clone();
    if dry_run {
        let count:i64=sqlx::query_scalar("SELECT COUNT(*) FROM proctor_snapshots WHERE captured_at<UTC_TIMESTAMP()-INTERVAL ? DAY").bind(retention).fetch_one(&mut conn).await?;
        result["snapshot_candidates"] = json!(count);
        return Ok(result);
    }
    let snapshots = crate::exams::purge_snapshots(state, retention).await?;
    result["purged_snapshots"] = snapshots["snapshots"].clone();
    result["purged_snapshot_files"] = snapshots["files"].clone();
    let names:Vec<String>=sqlx::query_scalar("SELECT CAST(TABLE_NAME AS CHAR CHARACTER SET utf8mb4) COLLATE utf8mb4_unicode_ci FROM information_schema.TABLES WHERE TABLE_SCHEMA=DATABASE() AND TABLE_TYPE='BASE TABLE'").fetch_all(&mut conn).await?;
    let mut analyzed = 0;
    for name in names {
        if !name.bytes().all(|b| b == b'_' || b.is_ascii_alphanumeric()) {
            continue;
        }
        sqlx::query(sqlx::AssertSqlSafe(format!("ANALYZE TABLE `{name}`")))
            .execute(&mut conn)
            .await?;
        analyzed += 1;
    }
    result["analyzed_tables"] = json!(analyzed);
    let text = result.to_string();
    sqlx::query("INSERT INTO ops_kv_state(`key`,value_json,updated_at) VALUES('maintenance_last_run',?,UTC_TIMESTAMP())
        ON DUPLICATE KEY UPDATE value_json=?,updated_at=UTC_TIMESTAMP()").bind(&text).bind(&text).execute(&mut conn).await?;
    conn.close().await?;
    Ok(result)
}
