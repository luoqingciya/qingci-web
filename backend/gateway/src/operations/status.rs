use super::*;
use qingci_accel::sysinfo_ops::*;
use std::{collections::HashMap, time::Instant};
pub(super) fn router() -> Router<Shared> {
    Router::new()
        .route("/system/status", get(status))
        .route("/system/history", get(history))
}
#[derive(Deserialize)]
struct Limits {
    limit: Option<usize>,
}
async fn history(_: AuthUser, Query(q): Query<Limits>) -> ResultJson {
    let limit = q.limit.unwrap_or(360).clamp(10, 1440);
    let raw = tokio::task::spawn_blocking(move || collect_server_history_json(limit))
        .await
        .map_err(|_| fail("历史数据读取失败"))?
        .map_err(fail)?;
    let points: Value = serde_json::from_str(&raw).map_err(|_| fail("历史数据解析失败"))?;
    Ok(ok(
        json!({"points":points,"count":points.as_array().map_or(0,Vec::len),"interval_seconds":60}),
    ))
}
pub(super) async fn telemetry() -> ResultValue {
    let raw = tokio::task::spawn_blocking(collect_server_status_json)
        .await
        .map_err(|_| fail("资源采集失败"))?
        .map_err(fail)?;
    serde_json::from_str(&raw).map_err(|_| fail("资源数据解析失败"))
}
async fn counters(s: &AppState) -> Result<HashMap<String, i64>, ApiError> {
    let stat=sqlx::query("SHOW GLOBAL STATUS WHERE Variable_name IN ('Threads_connected','Threads_running','Innodb_buffer_pool_reads','Innodb_buffer_pool_read_requests','Slow_queries','Uptime','Questions')").fetch_all(&s.db).await?;
    Ok(stat
        .iter()
        .map(|r| {
            (
                r.get::<String, _>(0),
                r.get::<String, _>(1).parse::<i64>().unwrap_or(0),
            )
        })
        .collect())
}

async fn database_sample(
    s: &AppState,
    previous: &mut Option<(i64, i64)>,
) -> Result<DatabaseSample, ApiError> {
    let max: i64 = sqlx::query_scalar("SELECT CAST(@@max_connections AS SIGNED)")
        .fetch_one(&s.db)
        .await?;
    let metrics = counters(s).await?;
    let get = |name: &str| {
        metrics
            .get(name)
            .copied()
            .ok_or_else(|| fail("数据库采样不完整"))
    };
    let (connections, slow, uptime) = (
        get("Threads_connected")?,
        get("Slow_queries")?,
        get("Uptime")?,
    );
    let delta = previous
        .replace((slow, uptime))
        .filter(|&(count, seconds)| count <= slow && seconds < uptime && uptime - seconds < 90)
        .map(|(count, _)| slow - count);
    Ok(DatabaseSample {
        connections,
        usage_percent: (10000. * connections as f64 / max.max(1) as f64).round() / 100.,
        slow_queries_delta: delta,
    })
}

pub(super) fn schedule(s: Shared) {
    tokio::spawn(async move {
        let mut previous = None;
        let mut failures = 0u32;
        let mut notified = false;
        let mut poll = tokio::time::interval(Duration::from_secs(60));
        poll.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            poll.tick().await;
            let db =
                tokio::time::timeout(Duration::from_secs(5), database_sample(&s, &mut previous))
                    .await
                    .ok()
                    .and_then(Result::ok);
            if db.is_none() {
                previous = None;
            }
            if !matches!(
                tokio::task::spawn_blocking(move || collect_history_sample(db)).await,
                Ok(Ok(()))
            ) {
                tracing::warn!("采集服务器历史数据失败");
            }
            if db.is_none()
                && !matches!(
                    tokio::time::timeout(
                        Duration::from_secs(5),
                        sqlx::query("SELECT 1").execute(&s.db)
                    )
                    .await,
                    Ok(Ok(_))
                )
            {
                failures = failures.saturating_add(1);
                if failures >= 2 && !notified {
                    notified = alerts::notify_db_offline(&s).await;
                }
            } else if failures > 0 {
                failures = 0;
                if notified
                    && alerts::load(&s).await.is_ok_and(|cfg| {
                        boolean(&cfg["alert_recovery_enabled"])
                            && boolean(&cfg["alert_resource_enabled"])
                    })
                {
                    alert(
                        &s,
                        "service_db_recovery",
                        "MySQL 已恢复",
                        "数据库连接已通过健康检查。",
                    )
                    .await;
                }
                notified = false;
            }
        }
    });
}

async fn db_metrics(s: &AppState) -> ResultValue {
    let start = Instant::now();
    let (version,limit,pool,threshold):(String,i64,i64,f64)=sqlx::query_as("SELECT VERSION(), CAST(@@max_connections AS SIGNED),CAST(@@innodb_buffer_pool_size AS SIGNED), CAST(@@GLOBAL.long_query_time AS DOUBLE)").fetch_one(&s.db).await?;
    let latency = start.elapsed().as_secs_f64() * 1000.;
    let metrics = counters(s).await?;
    let m = |k: &str| metrics.get(k).copied().unwrap_or_default();
    let read = m("Innodb_buffer_pool_read_requests");
    let hit = if read > 0 {
        100. - 100. * m("Innodb_buffer_pool_reads") as f64 / read as f64
    } else {
        100.
    };
    let mut result=row_json(&sqlx::query("SELECT COUNT(*) table_count,CAST(SUM(table_rows) AS SIGNED) total_rows,CAST(SUM(data_length) AS SIGNED) data_bytes,CAST(SUM(index_length) AS SIGNED) index_bytes,CAST(SUM(data_free) AS SIGNED) free_bytes FROM information_schema.tables WHERE table_schema=database()").fetch_one(&s.db).await?)?;
    let interval = kv(s, RUNTIME).await?["db_maintenance_interval_hours"]
        .as_i64()
        .unwrap_or(env_num("DB_MAINTENANCE_INTERVAL_HOURS", 6));
    let last = kv(s, "maintenance_last_run").await?;
    result["slow_query_threshold_seconds"] = json!(threshold);
    result.as_object_mut().unwrap().extend(json!({"status":"up","latency_ms":latency,"mysql_version":version,"max_connections":limit,"buffer_pool_size_bytes":pool,"threads_connected":m("Threads_connected"),"threads_running":m("Threads_running"),"connection_usage_percent":100.*m("Threads_connected") as f64/limit.max(1) as f64,"buffer_pool_hit_rate":hit,"slow_queries":m("Slow_queries"),"uptime_seconds":m("Uptime"),"questions":m("Questions"),"maintenance_enabled":interval>0,"maintenance_interval_hours":interval,"maintenance_last_run":last}).as_object().unwrap().clone());
    Ok(result)
}
async fn status(_: AuthUser, State(s): State<Shared>) -> ResultJson {
    let (host, data, certs) = tokio::join!(telemetry(), db_metrics(&s), certificates::list(&s));
    let mut host = host?;
    let mut summary = certificates::summary(&certs?);
    summary["cert_dir"] = json!(s.config.cert_dir);
    summary["reload_hook_configured"] = json!(!s.config.cert_reload_cmd.is_empty());
    host["ssl"] = summary;
    host["database"] = data?;
    let rss = tokio::fs::read_to_string("/proc/self/status")
        .await
        .ok()
        .and_then(|raw| {
            raw.lines().find_map(|l| {
                l.strip_prefix("VmRSS:")?
                    .split_whitespace()
                    .next()?
                    .parse::<u64>()
                    .ok()
            })
        })
        .map(|n| n * 1024);
    let version = env!("CARGO_PKG_VERSION");
    host["app"] = json!({"name":s.config.app_name,"env":s.config.app_env,"version":version,"runtime":"Rust","process_rss_bytes":rss,"accel":{"backend":"rust","version":version,"enabled":true}});
    host["gateway"] = json!({"status":"up","latency_ms":null,"url":format!("http://{}{}/gateway/health", s.config.bind_addr, crate::API_V1)});
    Ok(ok(host))
}
