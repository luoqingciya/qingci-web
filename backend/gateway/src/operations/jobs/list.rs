use super::history::entries;
use super::*;

pub(super) async fn list(_: AuthUser, State(s): State<Shared>) -> ResultJson {
    let hours = num(&runtime_values(&s).await?["db_maintenance_interval_hours"]);
    let dav: Option<(bool, i32, Option<i32>)> = sqlx::query_as(
        "SELECT enabled,auto_interval_hours,preferred_hour FROM webdav_configs WHERE id=1",
    )
    .fetch_optional(&s.db)
    .await?;
    let dav_hours = dav.map_or(0, |v| v.1);
    let git = crate::git_backup::schedule_summary().unwrap_or_default();
    let all: Vec<(String, String)> = sqlx::query_as(
        "SELECT `key`,value_json FROM ops_kv_state WHERE `key` LIKE 'job!_history:%' ESCAPE '!'",
    )
    .fetch_all(&s.db)
    .await?;
    let mut jobs = Vec::new();
    for job in Job::ALL {
        let name = job.name();
        let (title, interval, available, schedule) = match job {
            Job::Checks => ("服务巡检", job.interval_minutes(), true, None),
            Job::Certificates => ("证书到期与续签", job.interval_minutes(), true, None),
            Job::Maintenance => ("数据库维护", hours * 60, true, None),
            Job::WebDav => (
                "WebDAV 备份",
                i64::from(dav_hours) * 60,
                dav.is_some_and(|v| v.0),
                dav.and_then(|v| v.2),
            ),
            Job::Git => ("Git 变更归档", git.1 * 60, git.0, None),
        };
        let key = format!("job_history:{name}");
        let history = all
            .iter()
            .find(|(k, _)| k == &key)
            .map(|(_, v)| entries(v))
            .unwrap_or_default();
        jobs.push(
            json!({"name":name,"title":title,"interval_minutes":interval,"preferred_hour":schedule,
            "available":available,"running":job.running(),"history":history}),
        );
    }
    // Read only scheduling fields, never the target URL, headers or body of an HTTP job.
    let rows = sqlx::query(
        "SELECT id,name,enabled,schedule_type,interval_minutes,daily_hour,daily_minute,last_run_at,last_status \
         FROM platform_cron_jobs ORDER BY id DESC LIMIT 100",
    )
    .fetch_all(&s.db)
    .await?;
    let now = Utc::now().naive_utc();
    let mut custom = Vec::with_capacity(rows.len());
    for row in &rows {
        let mut job = row_json(row)?;
        job["running"] = crate::modules::cron::active_claim(
            row.try_get("last_status")?,
            row.try_get("last_run_at")?,
            now,
        )
        .into();
        custom.push(job);
    }
    Ok(ok(json!({"jobs":jobs,"custom":custom})))
}
