//! All fixed jobs use the same identity and admission control for timers and HTTP.
mod history;
mod list;

use super::*;
use tokio::sync::{Semaphore, SemaphorePermit};

pub(super) fn router() -> Router<Shared> {
    Router::new()
        .route("/ops/jobs", get(list::list))
        .route("/ops/jobs/{name}/run", post(run))
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Job {
    Checks,
    Certificates,
    Maintenance,
    WebDav,
    Git,
}

static SLOTS: [Semaphore; Job::ALL.len()] = [const { Semaphore::const_new(1) }; Job::ALL.len()];

impl Job {
    pub(crate) const ALL: [Self; 5] = [
        Self::Checks,
        Self::Certificates,
        Self::Maintenance,
        Self::WebDav,
        Self::Git,
    ];

    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Checks => "checks",
            Self::Certificates => "certificates",
            Self::Maintenance => "maintenance",
            Self::WebDav => "webdav",
            Self::Git => "git",
        }
    }

    fn parse(name: &str) -> Result<Self, ApiError> {
        Self::ALL
            .into_iter()
            .find(|j| j.name() == name)
            .ok_or_else(missing)
    }

    // First poll, then delay after completion, in seconds. For configurable
    // plans the domain checks its own due time each time it is polled.
    pub(crate) fn polling(self) -> (u64, u64) {
        match self {
            Self::Checks | Self::Maintenance => (60, 300),
            Self::Certificates => (90, 6 * 3600),
            Self::WebDav => (60, 60),
            Self::Git => (0, 60),
        }
    }

    fn interval_minutes(self) -> i64 {
        (self.polling().1 / 60) as i64
    }

    fn running(self) -> bool {
        SLOTS[self as usize].available_permits() == 0
    }

    pub(crate) fn reserve(self) -> Result<SemaphorePermit<'static>, ApiError> {
        SLOTS[self as usize]
            .try_acquire()
            .map_err(|_| ApiError::conflict("该任务正在执行"))
    }

    fn failure(self) -> &'static str {
        match self {
            Self::Checks => "巡检失败，请检查服务与告警记录",
            Self::Certificates => "续签异常，请查看证书签发日志",
            Self::Maintenance => "请检查数据库和网关日志",
            Self::WebDav => "请检查 WebDAV 配置与访问权限",
            Self::Git => "请检查 Git 仓库与对象存储配置",
        }
    }

    pub(crate) async fn record(self, s: &AppState, automatic: bool, summary: Option<&str>) {
        let trigger = if automatic { "auto" } else { "manual" };
        history::record_job(
            s,
            self.name(),
            trigger,
            summary.is_some(),
            summary.unwrap_or_else(|| self.failure()),
        )
        .await;
    }

    // None means the scheduled poll found no due work. Never turn an idle
    // poll into a success entry that would bury the last real backup.
    async fn execute(self, s: &Shared, automatic: bool) -> Result<Option<String>, ApiError> {
        let detail = match self {
            Self::Checks => {
                if !automatic {
                    crate::modules::gateway_rules::run_health_probes(s).await;
                }
                alerts::tick(s).await?;
                "服务巡检完成".to_owned()
            }
            Self::Certificates => {
                certificates::renew(s).await?;
                "证书到期检查完成".to_owned()
            }
            Self::Maintenance => {
                let report = crate::workspace_extra::run_maintenance(s, automatic).await?;
                if boolean(&report["skipped"]) {
                    return Ok(None);
                }
                format!("已分析 {} 张表", num(&report["analyzed_tables"]))
            }
            Self::WebDav => {
                let Some(result) = crate::backup::run_configured(s, automatic).await? else {
                    return Ok(None);
                };
                result.summary().to_owned()
            }
            Self::Git => {
                let count = if automatic {
                    let n = crate::git_backup::tick().await?;
                    if n == 0 {
                        return Ok(None);
                    }
                    n
                } else {
                    crate::git_backup::run_pending().await?
                };
                format!("已归档 {count} 个变更仓库")
            }
        };
        Ok(Some(detail))
    }

    async fn perform(self, s: &Shared, automatic: bool) -> Result<Option<String>, ApiError> {
        let result = self.execute(s, automatic).await;
        if matches!(result, Ok(None)) {
            return result;
        }
        self.record(
            s,
            automatic,
            result.as_ref().ok().and_then(Option::as_deref),
        )
        .await;
        if result.is_err() {
            let (key, title) = match (self, automatic) {
                (Self::WebDav, true) => ("backup_failed", "自动备份失败"),
                (Self::WebDav, false) => ("backup_webdav_failed", "手动备份失败"),
                (Self::Git, true) => ("backup_git_failed", "Git 自动归档失败"),
                (Self::Git, false) => ("backup_git_failed", "手动备份失败"),
                _ => return result,
            };
            alert(s, key, title, self.failure()).await;
        }
        result
    }

    pub(crate) async fn scheduled(self, s: &Shared) -> Duration {
        // An overlapping manual run is not a failed scheduled backup.
        let Ok(_slot) = self.reserve() else {
            return Duration::ZERO;
        };
        if let Err(error) = self.perform(s, true).await {
            tracing::warn!(name = self.name(), ?error, "自动运维任务未完成");
            if self == Self::WebDav {
                return Duration::from_secs(1800);
            }
        }
        Duration::ZERO
    }
}

async fn run(
    u: AuthUser,
    State(s): State<Shared>,
    client: Client,
    Path(name): Path<String>,
) -> ResultJson {
    let job = Job::parse(&name)?;
    let slot = job.reserve()?;
    // A disconnected browser must not interrupt a running backup or ACME operation.
    crate::background::spawn_write(async move {
        let _slot = slot;
        let result = job
            .perform(&s, false)
            .await
            .and_then(|v| v.ok_or_else(|| ApiError::conflict("已有规整任务正在执行")));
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

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn jobs_have_distinct_names_and_exclusive_independent_slots() {
        let mut permits = Vec::new();
        for job in Job::ALL {
            assert_eq!(Job::parse(job.name()).unwrap(), job);
            permits.push(job.reserve().unwrap());
            assert!(job.running());
            assert!(job.reserve().is_err());
        }
        drop(permits);
        assert!(Job::ALL.iter().all(|j| !j.running()));
        assert!(Job::parse("unknown").is_err());
    }
}
