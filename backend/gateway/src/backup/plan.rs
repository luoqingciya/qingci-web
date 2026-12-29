//! WebDAV execution is shared by explicit exports, the operations dashboard and periodic polling.
use super::*;
use crate::operations::Job;

#[derive(Serialize)]
pub(crate) struct BackupOutcome {
    record: Record,
    skipped: bool,
    fallback_to_full: bool,
    pruned_count: usize,
    prune_warning: bool,
}

impl BackupOutcome {
    pub(crate) fn summary(&self) -> &'static str {
        if self.skipped {
            "未检测到变更，沿用现有归档"
        } else {
            "已完成 WebDAV 备份"
        }
    }
}

pub(super) async fn run(_: AuthUser, State(s): State<S>, Json(v): Json<Value>) -> Result {
    let job = Job::WebDav;
    let slot = job.reserve()?;
    let guard = lock()?;
    crate::background::spawn_write(async move {
        let (_slot, _guard) = (slot, guard);
        let c = config(&s).await?;
        let result = execute(
            &s,
            &c,
            v["mode"] != "full",
            v["include_uploads"].as_bool().unwrap_or(c.include_uploads),
            "manual",
        )
        .await;
        job.record(&s, false, result.as_ref().ok().map(BackupOutcome::summary))
            .await;
        Ok(ok(result?))
    })
    .await
    .map_err(|_| io("WebDAV 任务中断"))?
}

fn due(c: &Config, now: chrono::DateTime<Utc>) -> bool {
    c.enabled
        && c.auto_interval_hours > 0
        && c.last_backup_at.is_none_or(|last| {
            now.naive_utc() - last >= chrono::Duration::hours(c.auto_interval_hours.into())
        })
        && c.preferred_hour
            .is_none_or(|hour| (now.hour() + 8) % 24 == hour as u32)
}

pub(crate) async fn run_configured(s: &AppState, automatic: bool) -> Result<Option<BackupOutcome>> {
    // Protect the target and credentials through the last receipt update.
    // A concurrent verification or restore simply defers a timer poll.
    let _guard = match lock() {
        Ok(guard) => guard,
        Err(_) if automatic => return Ok(None),
        Err(error) => return Err(error),
    };
    // An unconfigured or disabled site only needs a read, not a write every minute.
    let c = if automatic {
        let Some(c) =
            sqlx::query_as::<_, Config>("SELECT * FROM webdav_configs WHERE id=1 AND enabled=1")
                .fetch_optional(&s.db)
                .await?
        else {
            return Ok(None);
        };
        if !due(&c, Utc::now()) {
            return Ok(None);
        }
        c
    } else {
        let c = config(s).await?;
        if c.url.is_empty() {
            return Err(bad("请先配置 WebDAV 地址"));
        }
        c
    };
    let result = execute(
        s,
        &c,
        c.auto_mode != "full",
        c.include_uploads,
        if automatic { "auto" } else { "manual" },
    )
    .await;
    if automatic && result.is_err() {
        let _ = sqlx::query("UPDATE webdav_configs SET last_error='自动备份失败，请检查 WebDAV 配置和访问权限' WHERE id=1").execute(&s.db).await;
    }
    result.map(Some)
}

fn remote_matches(record: &Record, remote: &HashMap<String, u64>) -> bool {
    record.size_bytes > 0 && remote.get(&record.filename) == Some(&(record.size_bytes as u64))
}

async fn baseline(
    s: &AppState,
    c: &Config,
    dav: &Dav,
    existing: &[Record],
    history: &History,
    uploads: bool,
) -> Result<Value> {
    let Some(rec) = existing.iter().find(|r| r.status == "success") else {
        return Ok(Value::Null);
    };
    if rec.chain_depth >= i64::from(c.full_every_n) {
        return Ok(Value::Null);
    }
    let Ok(nodes) = chain(existing, &rec.backup_id) else {
        return Ok(Value::Null);
    };
    let prev = manifest(s, &rec.backup_id).await?;
    if prev["include_uploads"] != uploads || prev["alembic_revision"] != crate::schema::VERSION {
        return Ok(Value::Null);
    }
    // A server change or an out-of-band deletion cannot produce a new
    // incremental that depends on a missing remote ancestor.
    let remote = dav.list().await?.into_iter().collect::<HashMap<_, _>>();
    if nodes
        .iter()
        .any(|r| history.failed(&r.backup_id) || !remote_matches(r, &remote))
    {
        return Ok(Value::Null);
    }
    Ok(prev)
}

async fn prune(
    s: &AppState,
    dav: &Dav,
    all: &[Record],
    count: usize,
    newest: &str,
    history: &History,
) -> Result<usize> {
    let mut keep = BTreeSet::new();
    for record in all.iter().filter(|r| r.status == "success").take(count) {
        for node in chain(all, &record.backup_id)? {
            keep.insert(node.backup_id.as_str());
        }
    }
    let mut expired = all
        .iter()
        .filter(|r| !keep.contains(r.backup_id.as_str()) && r.status == "success")
        .collect::<Vec<_>>();
    if expired.is_empty() {
        return Ok(0);
    }
    // Clock skew or missing remote files: never remove the new archive,
    // or prune against a retention set that cannot be proven present.
    let remote = dav.list().await?.into_iter().collect::<HashMap<_, _>>();
    if !keep.contains(newest)
        || all.iter().any(|r| {
            keep.contains(r.backup_id.as_str())
                && (history.failed(&r.backup_id) || !remote_matches(r, &remote))
        })
    {
        return Err(bad("保留节点未在远端确认，已停止轮换"));
    }
    // Don't remove an ancestor if its dependent archive has been modified,
    // moved to a different server, or is otherwise unsafe to retire.
    for record in expired
        .iter()
        .filter(|r| history.failed(&r.backup_id) || !remote_matches(r, &remote))
    {
        for node in chain(all, &record.backup_id)? {
            keep.insert(node.backup_id.as_str());
        }
    }
    expired.sort_by_key(|r| std::cmp::Reverse(r.chain_depth));
    let mut pruned = 0;
    for r in expired {
        if keep.contains(r.backup_id.as_str()) {
            continue;
        }
        dav.delete(&r.filename).await?;
        sqlx::query("DELETE FROM backup_records WHERE id=?")
            .bind(r.id)
            .execute(&s.db)
            .await?;
        pruned += 1;
    }
    Ok(pruned)
}

async fn execute(
    s: &AppState,
    c: &Config,
    inc: bool,
    uploads: bool,
    trigger: &str,
) -> Result<BackupOutcome> {
    let mut dav = Dav::new(c)?;
    dav.ensure().await?;
    let existing = records(s).await?;
    let history = History::get(s, c).await?;
    let parent = if inc {
        baseline(s, c, &dav, &existing, &history, uploads).await?
    } else {
        Value::Null
    };
    let tmp = tempfile::tempdir().map_err(io)?;
    let snapshot = archive::snapshot(s, tmp.path(), &parent, uploads).await?;
    let skipped = snapshot.is_none();
    let id = if let Some((m, name)) = snapshot {
        let path = tmp.path().join(&name);
        dav.put(&name, &path).await?;
        insert(s, &m, &name, path.metadata().map_err(io)?.len(), trigger).await?;
        m["backup_id"].clone()
    } else {
        parent["backup_id"].clone()
    };
    // A no-op still completes this scheduling interval. The timestamp on
    // the latest archive itself always remains the actual creation time.
    sqlx::query(
        "UPDATE webdav_configs SET last_backup_at=UTC_TIMESTAMP(),last_error=NULL WHERE id=1",
    )
    .execute(&s.db)
    .await?;
    let mut all = if skipped { existing } else { records(s).await? };
    let index = all
        .iter()
        .position(|r| r.backup_id == id)
        .ok_or_else(|| bad("未找到备份记录"))?;
    let cleanup = prune(
        s,
        &dav,
        &all,
        c.retention_count as usize,
        &all[index].backup_id,
        &history,
    )
    .await;
    let prune_warning = cleanup.is_err();
    if let Err(error) = &cleanup {
        tracing::warn!("WebDAV 备份已完成，旧包清理未完成 {error:?}");
    }
    Ok(BackupOutcome {
        record: all.swap_remove(index),
        skipped,
        fallback_to_full: inc && parent.is_null(),
        pruned_count: cleanup.unwrap_or_default(),
        prune_warning,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn due_requires_both_interval_and_local_hour() {
        let now = chrono::DateTime::parse_from_rfc3339("2026-06-01T16:00:00Z")
            .unwrap()
            .to_utc();
        let mut config = Config {
            enabled: true,
            auto_interval_hours: 1,
            preferred_hour: Some(0),
            last_backup_at: Some(now.naive_utc() - chrono::Duration::hours(1)),
            updated_at: now.naive_utc(),
            url: String::new(),
            username: String::new(),
            password_encrypted: None,
            remote_dir: String::new(),
            auto_mode: "full".to_owned(),
            full_every_n: 7,
            retention_count: 14,
            include_uploads: true,
            verify_tls: true,
            last_error: None,
        };
        assert!(due(&config, now));
        assert!(!due(&config, now + chrono::Duration::hours(1)));
        config.last_backup_at = Some(now.naive_utc() - chrono::Duration::minutes(59));
        assert!(!due(&config, now));
        config.last_backup_at = None;
        assert!(due(&config, now));
        config.auto_interval_hours = 0;
        assert!(!due(&config, now));
        config.auto_interval_hours = 1;
        config.enabled = false;
        assert!(!due(&config, now));
    }
}
