//! Fixed maintenance actions. Untrusted job names are never commands or SQL.
use super::*;
use tokio::sync::Semaphore;

const JOBS: [&str; 5] = ["checks", "certificates", "maintenance", "webdav", "git"];
static SLOTS: [Semaphore; JOBS.len()] = [const { Semaphore::const_new(1) }; JOBS.len()];

pub(super) fn router() -> Router<Shared> {
    Router::new()
        .route("/ops/jobs", get(list))
        .route("/ops/jobs/{name}/run", post(run))
}

fn entries(raw: &str) -> Vec<Value> {
    serde_json::from_str::<Value>(raw)
        .ok()
        .and_then(|mut v| v["items"].as_array_mut().map(std::mem::take))
        .unwrap_or_default()
}

/// Only store action summaries, never the command output, remote URLs, or secrets.
pub async fn record_job(s: &AppState, name: &str, trigger: &str, success: bool, detail: &str) {
    async fn persist(s: &AppState, name: &str, entry: Value) -> Result<(), ApiError> {
        let key = format!("job_history:{name}");
        let mut tx = s.db.begin().await?;
        sqlx::query("INSERT IGNORE INTO ops_kv_state (`key`,value_json,updated_at) VALUES (?, '{}', UTC_TIMESTAMP())")
            .bind(&key).execute(&mut *tx).await?;
        let raw: String =
            sqlx::query_scalar("SELECT value_json FROM ops_kv_state WHERE `key`=? FOR UPDATE")
                .bind(&key)
                .fetch_one(&mut *tx)
                .await?;
        let mut items = entries(&raw);
        items.insert(0, entry);
        items.truncate(20);
        set_kv(&mut tx, &key, &json!({"items":items})).await?;
        tx.commit().await?;
        Ok(())
    }
    let entry = json!({"at":Utc::now(), "trigger":trigger, "success":success, "detail":detail.chars().take(180).collect::<String>()});
    if let Err(error) = persist(s, name, entry).await {
        tracing::warn!(name, ?error, "无法写入任务历史")
    }
}

async fn list(_: AuthUser, State(s): State<Shared>) -> ResultJson {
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
    for (i, name) in JOBS.iter().enumerate() {
        let (title, interval, available, schedule) = match *name {
            "checks" => ("服务巡检", 5, true, None),
            "certificates" => ("证书到期与续签", 360, true, None),
            "maintenance" => ("数据库维护", hours * 60, true, None),
            "webdav" => (
                "WebDAV 备份",
                i64::from(dav_hours) * 60,
                dav.is_some_and(|v| v.0),
                dav.and_then(|v| v.2),
            ),
            _ => ("Git 变更归档", git.1 * 60, git.0, None),
        };
        let key = format!("job_history:{name}");
        let history = all
            .iter()
            .find(|(k, _)| k == &key)
            .map(|(_, v)| entries(v))
            .unwrap_or_default();
        jobs.push(
            json!({"name":name,"title":title,"interval_minutes":interval,"preferred_hour":schedule,
            "available":available,"running":SLOTS[i].available_permits()==0,"history":history}),
        );
    }
    // Read only scheduling fields, never the target URL, headers or body of an HTTP job.
    let custom = sqlx::query("SELECT id,name,enabled,schedule_type,interval_minutes,daily_hour,daily_minute,last_run_at,last_status FROM platform_cron_jobs ORDER BY id DESC LIMIT 100")
        .fetch_all(&s.db).await?.iter().map(row_json).collect::<Result<Vec<_>,_>>()?;
    Ok(ok(json!({"jobs":jobs,"custom":custom})))
}

async fn execute(s: &Shared, name: &str) -> Result<String, ApiError> {
    match name {
        "checks" => alerts::tick(s).await.map(|()| "服务巡检完成".to_owned()),
        "certificates" => certificates::renew(s)
            .await
            .map(|()| "证书到期检查完成".to_owned()),
        "maintenance" => {
            let report = crate::workspace_extra::run_maintenance(s).await?;
            if boolean(&report["skipped"]) {
                return Err(ApiError::conflict("已有规整任务正在执行"));
            }
            Ok(format!("已分析 {} 张表", num(&report["analyzed_tables"])))
        }
        "webdav" => {
            let result = crate::backup::run_configured(s).await?;
            Ok(if boolean(&result.0["data"]["skipped"]) {
                "未检测到变更，沿用现有归档"
            } else {
                "已完成 WebDAV 备份"
            }
            .to_owned())
        }
        "git" => {
            let count = crate::git_backup::run_pending().await?;
            Ok(format!("已归档 {count} 个变更仓库"))
        }
        _ => Err(missing()),
    }
}

async fn perform(s: &Shared, name: &str, trigger: &str) -> Result<String, ApiError> {
    let i = JOBS
        .iter()
        .position(|&job| job == name)
        .ok_or_else(missing)?;
    let _slot = SLOTS[i]
        .try_acquire()
        .map_err(|_| ApiError::conflict("该任务正在执行"))?;
    if name == "checks" && trigger == "manual" {
        crate::modules::gateway_rules::run_health_probes(s).await;
    }
    let result = execute(s, name).await;
    let detail = result.as_deref().unwrap_or(match name {
        "checks" => "巡检失败，请检查服务与告警记录",
        "certificates" => "续签异常，请查看证书签发日志",
        "maintenance" => "请检查数据库和网关日志",
        "webdav" => "请检查 WebDAV 配置与访问权限",
        _ => "请检查 Git 仓库与对象存储配置",
    });
    record_job(s, name, trigger, result.is_ok(), detail).await;
    if result.is_err() && matches!(name, "webdav" | "git") {
        alert(s, &format!("backup_{name}_failed"), "手动备份失败", detail).await;
    }
    result
}

pub(super) async fn scheduled(s: &Shared, name: &str) {
    if let Err(error) = perform(s, name, "auto").await {
        tracing::warn!(name, ?error, "自动运维任务未完成");
    }
}

async fn run(
    u: AuthUser,
    State(s): State<Shared>,
    client: Client,
    Path(name): Path<String>,
) -> ResultJson {
    if !JOBS.contains(&name.as_str()) {
        return Err(missing());
    }
    // Leave a running backup/ACME operation intact even when a browser disconnects.
    tokio::spawn(async move {
        let result = perform(&s, &name, "manual").await;
        audit(
            &s,
            "ops",
            "job_run",
            &u.username,
            &client.ip,
            &name,
            if result.is_ok() {
                "手动任务完成"
            } else {
                "手动任务未完成"
            },
        )
        .await;
        Ok(ok(json!({"detail":result?})))
    })
    .await
    .map_err(|_| fail("维护任务中断"))?
}
