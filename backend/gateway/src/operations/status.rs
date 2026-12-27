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
    let points: Value = serde_json::from_str(
        &collect_server_history_json(q.limit.unwrap_or(360).clamp(10, 1440)).map_err(fail)?,
    )
    .map_err(|_| fail("历史数据解析失败"))?;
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
async fn db_metrics(s: &AppState) -> ResultValue {
    let start = Instant::now();
    let (version,limit,pool):(String,i64,i64)=sqlx::query_as("SELECT VERSION(), CAST(@@max_connections AS SIGNED),CAST(@@innodb_buffer_pool_size AS SIGNED)").fetch_one(&s.db).await?;
    let latency = start.elapsed().as_secs_f64() * 1000.;
    let stat=sqlx::query("SHOW GLOBAL STATUS WHERE Variable_name IN ('Threads_connected','Threads_running','Innodb_buffer_pool_reads','Innodb_buffer_pool_read_requests','Slow_queries','Uptime','Questions')").fetch_all(&s.db).await?;
    let metrics: HashMap<_, _> = stat
        .iter()
        .map(|r| {
            (
                r.get::<String, _>(0),
                r.get::<String, _>(1).parse::<i64>().unwrap_or(0),
            )
        })
        .collect();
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
