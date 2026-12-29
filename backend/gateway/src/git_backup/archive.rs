use super::storage::Storage;
use super::*;
use crate::secrets::{decrypt, encrypt};
use chrono::TimeDelta;

#[derive(Serialize, Deserialize, PartialEq)]
struct Target {
    endpoint: String,
    region: String,
    bucket: String,
    path_style: bool,
}
#[derive(Serialize, Deserialize)]
struct Plan {
    #[serde(flatten)]
    target: Target,
    prefix: String,
    enabled: bool,
    interval_hours: i64,
}
#[derive(Deserialize)]
pub(super) struct Input {
    #[serde(flatten)]
    plan: Plan,
    #[serde(default)]
    access_key: String,
    #[serde(default)]
    secret_key: String,
}
#[derive(Serialize, Deserialize)]
pub(super) struct Settings {
    #[serde(flatten)]
    plan: Plan,
    credentials_encrypted: Option<String>,
    // Also identifies the destination of an in-flight PUT. Changing the
    // interval, enabled flag or credentials does not invalidate receipts.
    target_changed_at: Option<DateTime<Utc>>,
}
impl Settings {
    fn next_target_at(&self, plan: &Plan, now: DateTime<Utc>) -> Option<DateTime<Utc>> {
        if self.credentials_encrypted.is_some()
            && (self.plan.target != plan.target || self.plan.prefix != plan.prefix)
        {
            Some(now)
        } else {
            self.target_changed_at
        }
    }
    pub(super) fn same_target(&self, repo: &Repo) -> bool {
        repo.archived_target_at == self.target_changed_at
    }
    pub(super) fn pending_since(&self, repo: &Repo) -> Option<DateTime<Utc>> {
        repo.refs_hash.as_ref()?;
        let changed = repo.sending_since.or(repo.pending_since);
        if repo.status.last_backup_at.is_some() && !self.same_target(repo) {
            // A new destination needs one full snapshot even without a push.
            return changed
                .into_iter()
                .chain(self.target_changed_at)
                .min()
                .or(repo.status.last_push_at);
        }
        if repo.refs_hash == repo.archived_refs_hash {
            return None;
        }
        changed.or(repo.status.last_push_at)
    }
    fn due(&self, repo: &Repo, now: DateTime<Utc>) -> bool {
        self.plan.enabled
            && self.pending_since(repo).is_some_and(|t| {
                now.signed_duration_since(t) >= TimeDelta::hours(self.plan.interval_hours)
            })
            && repo.retry_after.is_none_or(|t| now >= t)
    }
    pub(super) fn public(&self) -> Value {
        let mut v = json!(&self.plan);
        v["configured"] = json!(self.credentials_encrypted.is_some());
        v["has_credentials"] = v["configured"].clone();
        v
    }
    fn storage(&self) -> Result<Storage> {
        let token = self
            .credentials_encrypted
            .as_deref()
            .ok_or_else(|| bad("请先配置对象存储"))?;
        let raw = decrypt(token)
            .map_err(|_| bad("无法解密存储凭据，请检查 FERNET_KEY 或重新填写密钥"))?;
        let (access_key, secret_key) = serde_json::from_str(&raw).map_err(io)?;
        let t = &self.plan.target;
        let storage = Storage {
            endpoint: t.endpoint.clone(),
            region: t.region.clone(),
            bucket: t.bucket.clone(),
            prefix: self.plan.prefix.clone(),
            path_style: t.path_style,
            access_key,
            secret_key,
        };
        storage.validate().map_err(bad)?;
        Ok(storage)
    }
}
pub(super) fn settings() -> Result<Settings> {
    Ok(
        load(&root().join("storage.json"))?.unwrap_or_else(|| Settings {
            plan: Plan {
                target: Target {
                    endpoint: String::new(),
                    region: "us-east-1".into(),
                    bucket: String::new(),
                    path_style: true,
                },
                prefix: "git-backups".into(),
                enabled: false,
                interval_hours: 24,
            },
            credentials_encrypted: None,
            target_changed_at: None,
        }),
    )
}
pub(super) async fn configure(_: AuthUser, Json(input): Json<Input>) -> Result {
    let Input {
        mut plan,
        access_key,
        secret_key,
    } = input;
    if !(1..=720).contains(&plan.interval_hours) {
        return Err(bad("上传周期应为 1–720 小时"));
    }
    plan.prefix = plan.prefix.trim_matches('/').to_string();
    plan.target.endpoint = plan.target.endpoint.trim_end_matches('/').to_string();
    directory(&root())?;
    let _guard = lock(&root().join("storage.lock"))?;
    let old = settings()?;
    let target_changed_at = old.next_target_at(&plan, Utc::now());
    let credentials_encrypted = if !access_key.is_empty() && !secret_key.is_empty() {
        Some(encrypt(&json!([access_key, secret_key]).to_string())?)
    } else if access_key.is_empty() && secret_key.is_empty() && old.plan.target == plan.target {
        old.credentials_encrypted
    } else {
        return Err(bad("首次配置或更换目标时请同时填写访问密钥和秘密密钥"));
    };
    let config = Settings {
        plan,
        credentials_encrypted,
        target_changed_at,
    };
    config.storage()?;
    save(&root().join("storage.json"), &config)?;
    Ok(private_response(config.public()))
}
pub(super) async fn test(_: AuthUser) -> Result {
    settings()?.storage()?.test().await.map_err(bad)?;
    Ok(private_response(json!({"ok":true})))
}
pub(super) async fn manual(
    _: AuthUser,
    State(s): State<Shared>,
    Path(slug): Path<String>,
) -> Result {
    // A browser timeout must not interrupt an upload or lose its receipt.
    crate::background::spawn_write(async move {
        let _slot = crate::operations::Job::Git.reserve()?;
        let repo = run(&slug, Trigger::Single)
            .await?
            .ok_or_else(|| bad("此仓库暂无推送"))?;
        Ok(private_response(repo.public(
            &policy()?,
            &host(&s),
            &slug,
            &settings()?,
        )))
    })
    .await
    .map_err(io)?
}
#[derive(Clone, Copy)]
enum Trigger {
    Single,
    Scheduled,
    Pending,
}
impl Trigger {
    fn on_busy(self) -> Result<Option<Repo>> {
        if matches!(self, Self::Scheduled) {
            Ok(None)
        } else {
            Err(busy())
        }
    }

    fn eligible(self, cfg: &Settings, repo: &Repo) -> bool {
        match self {
            Self::Single => true,
            Self::Scheduled => cfg.due(repo, Utc::now()),
            Self::Pending => cfg.plan.enabled && cfg.pending_since(repo).is_some(),
        }
    }

    // A push may have reverted every change while the object store was
    // processing this PUT. A cancelled automatic backup needs no retry or
    // alarm. A manual caller still needs the actual result of its request.
    fn put_failed(
        self,
        dir: &FsPath,
        cfg: &Settings,
        snapshot: &Repo,
        latest: &mut Repo,
        message: String,
    ) -> Result<Option<Repo>> {
        if latest.refs_hash == snapshot.refs_hash || cfg.pending_since(latest).is_some() {
            failure(dir, latest, &message)?;
        } else if matches!(self, Self::Scheduled) {
            return Ok(None);
        }
        Err(bad(message))
    }
}
pub(crate) fn schedule_summary() -> Result<(bool, i64)> {
    let cfg = settings()?;
    Ok((
        cfg.plan.enabled && cfg.credentials_encrypted.is_some(),
        cfg.plan.interval_hours,
    ))
}
pub(crate) async fn tick() -> Result<usize> {
    scan(Trigger::Scheduled).await
}
pub(crate) async fn run_pending() -> Result<usize> {
    if !schedule_summary()?.0 {
        return Err(bad("请先启用 Git 对象存储备份"));
    }
    scan(Trigger::Pending).await
}
async fn scan(trigger: Trigger) -> Result<usize> {
    let cfg = settings()?;
    let mut count = 0;
    let mut failed = false;
    for slug in slugs()? {
        match Repo::load(&repo_dir(&slug)?) {
            Ok(repo) if repo.receiving || trigger.eligible(&cfg, &repo) => {
                match run(&slug, trigger).await {
                    Ok(Some(_)) => count += 1,
                    Ok(None) => (),
                    Err(error) => {
                        failed = true;
                        tracing::warn!(%slug,?error,"Git 定时备份未完成");
                    }
                }
            }
            Err(error) => {
                failed = true;
                tracing::warn!(%slug,?error,"读取 Git 仓库状态失败");
            }
            _ => {}
        }
    }
    if failed {
        Err(bad("部分仓库未能归档，请检查 Git 备份记录"))
    } else {
        Ok(count)
    }
}

// Job::Git serializes packing. New pushes can proceed during S3 transfer.
// A receipt may clear the dirty flag only for the snapshot it actually covered.
async fn run(slug: &str, trigger: Trigger) -> Result<Option<Repo>> {
    let Some((guard, dir, mut repo)) = try_edit(slug)? else {
        return trigger.on_busy();
    };
    let Some(_job) = try_lock(&dir.join("backup.lock"))? else {
        return trigger.on_busy();
    };
    let config = settings()?;
    if repo.receiving {
        transport::reconcile(&dir, &mut repo).await?;
    }
    if repo.refs_hash.is_none() || !trigger.eligible(&config, &repo) {
        return Ok(None);
    }
    let prefix = &config.plan.prefix;
    let file = format!(
        "{slug}/{}-{}.bundle",
        Utc::now().format("%Y%m%dT%H%M%SZ"),
        &random()[..12]
    );
    let key = if prefix.is_empty() {
        file
    } else {
        format!("{prefix}/{file}")
    };
    let result = async {
        let storage = config.storage()?;
        let stage = tempfile::tempdir_in(&dir).map_err(io)?;
        let bundle = git::bundle(&dir, stage.path()).await?;
        // On Unix the open descriptor stays valid after the temporary path
        // is removed. No archive is left on disk if the upload is interrupted.
        Ok((storage, bundle))
    }
    .await;
    let (storage, bundle) = match result {
        Ok(details) => details,
        Err(error) => {
            failure(
                &dir,
                &mut repo,
                "生成归档失败，请检查仓库、存储配置、密钥和可用空间",
            )?;
            return Err(error);
        }
    };
    begin_upload(&dir, &mut repo)?;
    drop(guard);
    let bytes = bundle.bytes;
    let outcome = storage.put(&key, bundle).await;
    // Merge into the latest state after any concurrent push or token change.
    // An unbounded blocking flock would also prevent Tokio from shutting down.
    let lock_path = dir.join("write.lock");
    let _guard = loop {
        if let Some(file) = try_lock(&lock_path)? {
            break file;
        }
        tokio::time::sleep(Duration::from_millis(75)).await;
    };
    let mut latest = Repo::load(&dir)?;
    if let Err(message) = outcome {
        return trigger.put_failed(&dir, &config, &repo, &mut latest, message);
    }
    record_success(&mut latest, &repo, &config, key, bytes);
    latest.save(&dir)?;
    Ok(Some(latest))
}

fn begin_upload(dir: &FsPath, repo: &mut Repo) -> Result<()> {
    repo.sending_since = repo.sending_since.or(repo.pending_since.take());
    repo.save(dir)
}

fn record_success(latest: &mut Repo, snapshot: &Repo, config: &Settings, key: String, bytes: u64) {
    latest.status.last_key = Some(key);
    latest.status.last_bytes = Some(bytes);
    latest.status.last_backup_at = Some(Utc::now());
    latest.status.last_error = None;
    latest.retry_after = None;
    latest.archived_refs_hash.clone_from(&snapshot.refs_hash);
    latest.archived_target_at = config.target_changed_at;
    latest.sending_since = None;
    if latest.refs_hash == snapshot.refs_hash || latest.refs_hash.is_none() {
        latest.pending_since = None;
    } else {
        latest.pending_since = latest.pending_since.or(latest.status.last_push_at);
    }
}

fn failure(dir: &FsPath, repo: &mut Repo, message: &str) -> Result<()> {
    repo.pending_since = repo.sending_since.take().or(repo.pending_since);
    repo.status.last_error = Some(message.to_owned());
    repo.retry_after = Some(Utc::now() + TimeDelta::minutes(15));
    repo.save(dir)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn scheduled_scan_defers_busy_repos_but_manual_requests_report_conflict() {
        let dir = repo_dir("busy").unwrap();
        directory(&dir).unwrap();
        let _guard = lock(&dir.join("write.lock")).unwrap();
        assert!(run("busy", Trigger::Scheduled).await.unwrap().is_none());
        assert!(run("busy", Trigger::Single).await.is_err());
        assert!(run("busy", Trigger::Pending).await.is_err());
    }

    fn hourly() -> Settings {
        let mut cfg = settings().unwrap();
        cfg.plan.enabled = true;
        cfg.plan.interval_hours = 1;
        cfg.credentials_encrypted = Some("configured".into());
        cfg
    }

    fn at(minutes: i64) -> DateTime<Utc> {
        DateTime::UNIX_EPOCH + TimeDelta::minutes(minutes)
    }

    fn delivered(cfg: &Settings) -> Repo {
        let mut snapshot = Repo::default();
        snapshot.record_refs(Some("a".into()), at(0));
        let mut repo = Repo::default();
        repo.record_refs(Some("a".into()), at(0));
        record_success(&mut repo, &snapshot, cfg, "a.bundle".into(), 128);
        repo
    }

    #[test]
    fn scheduled_upload_requires_net_ref_changes() {
        let cfg = hourly();
        let mut repo = Repo::default();
        assert!(!cfg.due(&repo, at(60)));
        repo.record_refs(Some("a".into()), at(0));
        repo.record_refs(Some("a".into()), at(10));
        assert_eq!(repo.status.last_push_at, Some(at(0)));
        repo.record_refs(Some("b".into()), at(20));
        assert!(!cfg.due(&repo, at(59)));
        assert!(cfg.due(&repo, at(60)));

        let mut repo = delivered(&cfg);
        repo.record_refs(Some("a".into()), at(80));
        assert!(!cfg.due(&repo, at(170)));
        repo.record_refs(Some("b".into()), at(180));
        repo.record_refs(Some("a".into()), at(230));
        assert_eq!(cfg.pending_since(&repo), None);
        assert!(!cfg.due(&repo, at(240)));
        repo.record_refs(None, at(250));
        assert_eq!(cfg.pending_since(&repo), None);
        repo.record_refs(Some("a".into()), at(260));
        assert!(!cfg.due(&repo, at(340)));
        assert_eq!(repo.status.last_key.as_deref(), Some("a.bundle"));
    }

    #[test]
    fn reverted_push_during_failed_upload_does_not_raise_a_scheduled_alarm() {
        let cfg = hourly();
        let mut snapshot = delivered(&cfg);
        snapshot.record_refs(Some("b".into()), at(90));
        begin_upload(&root(), &mut snapshot).unwrap();
        let mut latest = Repo::load(&root()).unwrap();
        latest.record_refs(Some("a".into()), at(151));
        assert!(Trigger::Scheduled
            .put_failed(&root(), &cfg, &snapshot, &mut latest, "503".into())
            .unwrap()
            .is_none());
        assert!(Trigger::Single
            .put_failed(&root(), &cfg, &snapshot, &mut latest, "503".into())
            .is_err());
        assert!(latest.status.last_error.is_none() && latest.retry_after.is_none());
        latest.record_refs(Some("c".into()), at(152));
        assert!(Trigger::Scheduled
            .put_failed(&root(), &cfg, &snapshot, &mut latest, "503".into())
            .is_err());
        assert!(latest.status.last_error.is_some() && latest.retry_after.is_some());
    }

    #[test]
    fn failed_put_keeps_baseline_and_reverting_cancels_retry() {
        let cfg = hourly();
        let mut repo = delivered(&cfg);
        repo.record_refs(Some("b".into()), at(90));
        begin_upload(&root(), &mut repo).unwrap();
        failure(&root(), &mut repo, "503").unwrap();
        let mut repo = Repo::load(&root()).unwrap();
        let retry = repo.retry_after.unwrap();
        assert_eq!(cfg.pending_since(&repo), Some(at(90)));
        assert!(!cfg.due(&repo, retry - TimeDelta::seconds(1)));
        assert!(cfg.due(&repo, retry));
        repo.record_refs(Some("a".into()), retry);
        assert_eq!(cfg.pending_since(&repo), None);
        assert!(repo.status.last_error.is_none() && repo.retry_after.is_none());
    }

    #[test]
    fn receipt_only_covers_the_snapshot_sent_even_after_restart() {
        let cfg = hourly();
        let mut snapshot = delivered(&cfg);
        snapshot.record_refs(Some("b".into()), at(90));
        begin_upload(&root(), &mut snapshot).unwrap();
        let mut latest = Repo::load(&root()).unwrap();
        assert!(cfg.due(&latest, at(150)));
        latest.record_refs(Some("c".into()), at(151));
        latest.record_refs(Some("d".into()), at(152));
        record_success(&mut latest, &snapshot, &cfg, "b.bundle".into(), 256);
        latest.save(&root()).unwrap();
        let mut snapshot = Repo::load(&root()).unwrap();
        assert_eq!(cfg.pending_since(&snapshot), Some(at(151)));
        assert!(!cfg.due(&snapshot, at(210)));
        assert!(cfg.due(&snapshot, at(211)));

        begin_upload(&root(), &mut snapshot).unwrap();
        let mut latest = Repo::load(&root()).unwrap();
        latest.record_refs(Some("e".into()), at(212));
        latest.record_refs(Some("d".into()), at(213));
        record_success(&mut latest, &snapshot, &cfg, "d.bundle".into(), 512);
        assert_eq!(cfg.pending_since(&latest), None);
    }

    #[test]
    fn destination_changes_require_a_fresh_snapshot_but_schedule_changes_do_not() {
        let old = hourly();
        let mut new = hourly();
        new.plan.enabled = false;
        new.plan.interval_hours = 2;
        assert_eq!(old.next_target_at(&new.plan, at(70)), None);
        new.plan.prefix = "another".into();
        new.target_changed_at = old.next_target_at(&new.plan, at(71));
        assert_eq!(new.target_changed_at, Some(at(71)));
        let mut latest = delivered(&old);
        assert_eq!(new.pending_since(&latest), Some(at(71)));
        assert!(!new.due(&latest, at(191)));
        new.plan.enabled = true;
        assert!(new.due(&latest, at(191)));
        save(&root().join("storage.json"), &new).unwrap();
        latest.record_refs(Some("b".into()), at(192));
        failure(&root(), &mut latest, "503").unwrap();
        latest.record_refs(Some("a".into()), at(193));
        assert!(latest.retry_after.is_some());
        assert_eq!(new.pending_since(&latest), Some(at(71)));
        let snapshot = delivered(&old);
        record_success(&mut latest, &snapshot, &new, "another/a.bundle".into(), 128);
        assert_eq!(new.pending_since(&latest), None);
        let mut next = settings().unwrap();
        next.plan.target.bucket = "new-bucket".into();
        assert_eq!(new.next_target_at(&next.plan, at(200)), Some(at(200)));
    }

    #[test]
    fn legacy_receipts_only_establish_a_baseline_for_clean_repositories() {
        let mut data = json!({
            "github_repo":"", "epoch":"epoch", "receiving":false, "refs_hash":"a",
            "status":{"last_backup_at":at(60), "last_push_at":at(0)}
        });
        let path = root().join("repo.json");
        save(&path, &data).unwrap();
        let cfg = hourly();
        let mut clean = Repo::load(&root()).unwrap();
        assert_eq!(cfg.pending_since(&clean), None);
        clean.record_refs(Some("b".into()), at(80));
        clean.record_refs(Some("a".into()), at(90));
        assert_eq!(cfg.pending_since(&clean), None);
        data["pending_since"] = json!(at(80));
        save(&path, &data).unwrap();
        let dirty = Repo::load(&root()).unwrap();
        assert!(cfg.due(&dirty, at(140)));
    }
}
