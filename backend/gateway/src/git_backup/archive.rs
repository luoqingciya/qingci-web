use super::storage::Storage;
use super::*;
use crate::secrets::{decrypt, encrypt};
use chrono::TimeDelta;
use tokio::sync::Semaphore;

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
}
impl Settings {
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
    tokio::spawn(async move {
        let repo = run(&slug, false)
            .await?
            .ok_or_else(|| bad("此仓库暂无推送"))?;
        Ok(private_response(repo.public(&policy()?, &host(&s), &slug)))
    })
    .await
    .map_err(io)?
}
fn due(plan: &Plan, repo: &Repo, now: DateTime<Utc>) -> bool {
    plan.enabled
        && repo
            .pending_since
            .is_some_and(|t| now.signed_duration_since(t) >= TimeDelta::hours(plan.interval_hours))
        && repo.retry_after.is_none_or(|t| now >= t)
}
pub(super) async fn tick() -> Result<()> {
    let cfg = settings()?;
    for slug in slugs()? {
        match Repo::load(&repo_dir(&slug)?) {
            Ok(repo) if repo.receiving || due(&cfg.plan, &repo, Utc::now()) => {
                if let Err(error) = run(&slug, true).await {
                    tracing::warn!(%slug,?error,"Git 定时备份未完成")
                }
            }
            Err(error) => tracing::warn!(%slug,?error,"读取 Git 仓库状态失败"),
            _ => {}
        }
    }
    Ok(())
}

// Only one pack job per server. New pushes can proceed during S3 transfer.
// A receipt may clear the dirty flag only for the snapshot it actually covered.
static PACK: Semaphore = Semaphore::const_new(1);
async fn run(slug: &str, scheduled: bool) -> Result<Option<Repo>> {
    let _slot = PACK
        .try_acquire()
        .map_err(|_| ApiError::conflict("已有 Git 备份正在执行"))?;
    let (guard, dir, mut repo) = edit(slug)?;
    let _job = lock(&dir.join("backup.lock"))?;
    let config = settings()?;
    if repo.receiving {
        transport::reconcile(&dir, &mut repo).await?;
    }
    if repo.status.last_push_at.is_none() || (scheduled && !due(&config.plan, &repo, Utc::now())) {
        return Ok(None);
    }
    let push = repo.status.last_push_at;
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
        git::bundle(&dir, stage.path()).await?;
        let path = stage.path().join("backup.bundle");
        let bytes = fs::metadata(&path).map_err(io)?.len();
        if bytes > 5 * 1024 * 1024 * 1024 {
            return Err(bad("归档超过 5 GiB，超出单次对象上传限制"));
        }
        Ok((storage, stage, bytes))
    }
    .await;
    let (storage, stage, bytes) = match result {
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
    drop(guard);
    let outcome = storage.put(&key, &stage.path().join("backup.bundle")).await;
    // A push or token change may have happened during the transfer. Wait for
    // its write lock outside the async runtime and merge into current state.
    let lock_path = dir.join("write.lock");
    let _guard = tokio::task::spawn_blocking(move || {
        let file = File::options().read(true).write(true).open(lock_path)?;
        file.lock()?;
        std::io::Result::Ok(file)
    })
    .await
    .map_err(io)?
    .map_err(io)?;
    let mut latest = Repo::load(&dir)?;
    if let Err(message) = outcome {
        failure(&dir, &mut latest, &message)?;
        return Err(bad(message));
    }
    latest.status.last_key = Some(key);
    latest.status.last_bytes = Some(bytes);
    latest.status.last_backup_at = Some(Utc::now());
    latest.status.last_error = None;
    latest.retry_after = None;
    let current = settings()?.plan;
    if latest.status.last_push_at == push
        && current.target == config.plan.target
        && current.prefix == config.plan.prefix
    {
        latest.pending_since = None;
    }
    latest.save(&dir)?;
    Ok(Some(latest))
}

fn failure(dir: &FsPath, repo: &mut Repo, message: &str) -> Result<()> {
    repo.status.last_error = Some(message.to_owned());
    repo.retry_after = Some(Utc::now() + TimeDelta::minutes(15));
    repo.save(dir)
}
