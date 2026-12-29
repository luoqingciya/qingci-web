//! 独立的推送入口和私有暂存卷。站点 WebDAV 恢复不能复活已撤销的推送凭据。
mod archive;
mod git;
mod oidc;
mod storage;
mod transport;

use crate::{
    auth::{sha256_hex, AuthUser},
    response::{private_response, ApiError},
    AppState,
};
use axum::{
    extract::{MatchedPath, Path, Request, State},
    http::{header, StatusCode},
    middleware::Next,
    response::{IntoResponse, Response},
    routing::{get, post, put},
    Json, Router,
};
use chrono::{DateTime, Utc};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    fs::{self, File},
    io::ErrorKind,
    os::unix::fs::DirBuilderExt,
    path::{Path as FsPath, PathBuf},
    sync::Arc,
    time::Duration,
};
use tempfile::NamedTempFile;

type Shared = Arc<AppState>;
type Result<T = Response> = std::result::Result<T, ApiError>;
fn bad(msg: impl Into<String>) -> ApiError {
    ApiError::param_invalid(msg)
}
fn io(e: impl std::fmt::Display) -> ApiError {
    ApiError::internal(format!("Git 备份失败 {e}"))
}
#[cfg(test)]
fn root() -> PathBuf {
    thread_local! { static DIR: tempfile::TempDir = tempfile::tempdir().unwrap(); }
    DIR.with(|dir| dir.path().to_path_buf())
}
#[cfg(not(test))]
fn root() -> PathBuf {
    std::env::var_os("GIT_BACKUP_DIR")
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("git-backups"))
}
fn directory(path: &FsPath) -> Result<()> {
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(path)
        .map_err(io)
}
fn load<T: DeserializeOwned>(path: &FsPath) -> Result<Option<T>> {
    match fs::read(path) {
        Ok(bytes) => serde_json::from_slice(&bytes).map(Some).map_err(io),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(e) => Err(io(e)),
    }
}
fn save(path: &FsPath, value: &impl Serialize) -> Result<()> {
    let dir = path.parent().ok_or_else(|| bad("无效目录"))?;
    let mut temp = NamedTempFile::new_in(dir).map_err(io)?;
    serde_json::to_writer(&mut temp, value).map_err(io)?;
    temp.as_file().sync_all().map_err(io)?;
    temp.persist(path).map_err(io)?;
    Ok(())
}
// 锁文件与元数据分离，原子替换元数据后仍保持跨进程互斥。
fn lock(path: &FsPath) -> Result<File> {
    let handle = File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)
        .map_err(io)?;
    handle
        .try_lock()
        .map_err(|_| ApiError::conflict("仓库正在处理其他操作，请稍后重试"))?;
    Ok(handle)
}
fn host(s: &AppState) -> String {
    let site = s
        .config
        .site_domain
        .split(':')
        .next()
        .unwrap_or_default()
        .trim_end_matches('.')
        .to_ascii_lowercase();
    let base = ["www.", "admin.", "blog.", "share.", "exam."]
        .iter()
        .find_map(|prefix| site.strip_prefix(prefix))
        .unwrap_or(&site);
    format!("git.{base}")
}
pub(crate) fn reserve(s: &AppState, domain: Option<&str>) -> Result<()> {
    if domain.is_some_and(|d| d.trim_end_matches('.').eq_ignore_ascii_case(&host(s))) {
        return Err(bad("此域名已保留给 Git 备份服务"));
    }
    Ok(())
}

const REFS: &str = "/{repo}/info/refs";
const RECEIVE: &str = "/{repo}/git-receive-pack";
const ACTIONS: &str = "/actions/{bundle}";
const HEALTH: &str = "/healthz";

pub(super) async fn isolate_host(State(s): State<Shared>, req: Request, next: Next) -> Response {
    let path = req
        .extensions()
        .get::<MatchedPath>()
        .map(MatchedPath::as_str);
    let is_push = matches!(path, Some(REFS | RECEIVE | ACTIONS | HEALTH));
    let git_host = req
        .headers()
        .get(header::HOST)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.split(':').next())
        .filter(|h| {
            h.get(..4)
                .is_some_and(|prefix| prefix.eq_ignore_ascii_case("git."))
        })
        .is_some_and(|h| h.trim_end_matches('.').eq_ignore_ascii_case(&host(&s)));
    if is_push != git_host {
        return StatusCode::NOT_FOUND.into_response();
    }
    if is_push
        && s.config.is_production()
        && req
            .headers()
            .get("x-forwarded-proto")
            .and_then(|v| v.to_str().ok())
            != Some("https")
    {
        return StatusCode::FORBIDDEN.into_response();
    }
    next.run(req).await
}
pub fn router() -> Router<Shared> {
    Router::new()
        .route("/git-backup/mode", put(switch))
        .route("/git-backup/status", get(status))
        .route("/git-backup/storage", put(archive::configure))
        .route("/git-backup/test", post(archive::test))
        .route("/git-backup/repos", post(create))
        .route("/git-backup/repos/{slug}", put(change))
        .route("/git-backup/repos/{slug}/rotate", post(rotate))
        .route("/git-backup/repos/{slug}/revoke", post(revoke))
        .route("/git-backup/repos/{slug}/run", post(archive::manual))
}
pub(crate) fn push_router() -> Router<Shared> {
    Router::new()
        .route(REFS, get(transport::advertise))
        .route(RECEIVE, post(transport::receive))
        .route(ACTIONS, put(transport::actions))
        .route(HEALTH, get(|| async { "ok\n" }))
}
#[derive(Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Debug)]
#[serde(rename_all = "lowercase")]
enum Mode {
    Actions,
    Local,
}

// Changing the epoch invalidates every token in one rename, including when the
// operator later switches back. An in-flight upload rechecks it before commit.
#[derive(Serialize, Deserialize)]
struct Policy {
    mode: Mode,
    epoch: String,
}
fn policy() -> Result<Policy> {
    Ok(load(&root().join("source.json"))?.unwrap_or(Policy {
        mode: Mode::Actions,
        epoch: String::new(),
    }))
}
fn read_policy() -> Result<(File, Policy)> {
    directory(&root())?;
    let f = File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(root().join("source.lock"))
        .map_err(io)?;
    f.try_lock_shared()
        .map_err(|_| ApiError::conflict("正在切换推送来源"))?;
    Ok((f, policy()?))
}
#[derive(Deserialize)]
struct SelectMode {
    mode: Mode,
}
async fn switch(_: AuthUser, Json(input): Json<SelectMode>) -> Result {
    directory(&root())?;
    let _guard = lock(&root().join("source.lock"))?;
    let current = policy()?;
    if current.mode != input.mode || current.epoch.is_empty() {
        save(
            &root().join("source.json"),
            &Policy {
                mode: input.mode,
                epoch: random(),
            },
        )?;
    }
    Ok(private_response(json!({"mode":input.mode})))
}
fn issuance_policy() -> Result<(File, Policy)> {
    let (lockfile, p) = read_policy()?;
    if !p.epoch.is_empty() {
        return Ok((lockfile, p));
    }
    drop(lockfile);
    {
        let _guard = lock(&root().join("source.lock"))?;
        if policy()?.epoch.is_empty() {
            save(
                &root().join("source.json"),
                &Policy {
                    mode: Mode::Actions,
                    epoch: random(),
                },
            )?;
        }
    }
    read_policy()
}

#[derive(Serialize, Deserialize)]
struct Source {
    mode: Mode,
    #[serde(default)]
    github_repo: String,
}
impl Source {
    fn validate(mut self) -> Result<Self> {
        if self.mode == Mode::Local {
            self.github_repo.clear();
        } else {
            self.github_repo = self.github_repo.trim().to_owned();
            let (owner, repo) = self.github_repo.split_once('/').unwrap_or_default();
            if owner.is_empty()
                || owner.len() > 39
                || !owner
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || c == b'-')
                || matches!(repo, "" | "." | "..")
                || repo.len() > 100
                || !repo
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b"-_.".contains(&c))
            {
                return Err(bad("请填写 GitHub 仓库全名，例如 owner/repo"));
            }
        }
        Ok(self)
    }
}
#[derive(Serialize, Deserialize, Default)]
struct Status {
    last_push_at: Option<DateTime<Utc>>,
    last_backup_at: Option<DateTime<Utc>>,
    last_key: Option<String>,
    last_bytes: Option<u64>,
    last_error: Option<String>,
}
#[derive(Serialize, Deserialize, Default)]
struct Repo {
    github_repo: String,
    epoch: String,
    token_hash: Option<String>,
    pending_since: Option<DateTime<Utc>>,
    // Keep the original clock across retries and restarts, while new pushes
    // during a PUT start a separate clock for the next snapshot.
    sending_since: Option<DateTime<Utc>>,
    retry_after: Option<DateTime<Utc>>,
    // Persist the intent before Git moves any ref. Reconcile after a restart
    // even if the process died before writing the delivery receipt.
    receiving: bool,
    refs_hash: Option<String>,
    archived_refs_hash: Option<String>,
    archived_target_at: Option<DateTime<Utc>>,
    status: Status,
}
fn random() -> String {
    hex::encode(rand::random::<[u8; 32]>())
}
fn valid_slug(slug: &str) -> bool {
    (1..=63).contains(&slug.len())
        && slug.bytes().enumerate().all(|(i, b)| {
            b.is_ascii_lowercase() || b.is_ascii_digit() || (i > 0 && b"-_".contains(&b))
        })
}
fn repo_dir(slug: &str) -> Result<PathBuf> {
    if !valid_slug(slug) {
        return Err(bad(
            "仓库标识应为 1–63 位小写字母、数字、短横线或下划线，首位为字母或数字",
        ));
    }
    Ok(root().join("repos").join(slug))
}
fn slugs() -> Result<Vec<String>> {
    let iter = match fs::read_dir(root().join("repos")) {
        Ok(iter) => iter,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(vec![]),
        Err(e) => return Err(io(e)),
    };
    let mut names = vec![];
    for entry in iter {
        let entry = entry.map_err(io)?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if valid_slug(&name)
            && entry.file_type().map_err(io)?.is_dir()
            && entry.path().join("repo.json").is_file()
        {
            names.push(name)
        }
    }
    names.sort();
    Ok(names)
}
impl Repo {
    fn load(dir: &FsPath) -> Result<Self> {
        let mut repo: Self =
            load(&dir.join("repo.json"))?.ok_or_else(|| ApiError::not_found("仓库不存在"))?;
        // Only a clean legacy repository can prove which refs were archived.
        // Capture that baseline before the next push changes refs_hash.
        if repo.archived_refs_hash.is_none()
            && repo.status.last_backup_at.is_some()
            && repo.pending_since.is_none()
            && repo.sending_since.is_none()
        {
            repo.archived_refs_hash.clone_from(&repo.refs_hash);
        }
        Ok(repo)
    }
    fn save(&self, dir: &FsPath) -> Result<()> {
        save(&dir.join("repo.json"), self)
    }
    fn record_refs(&mut self, hash: Option<String>, now: DateTime<Utc>) {
        if self.refs_hash == hash {
            return;
        }
        self.refs_hash = hash;
        self.status.last_push_at = self.refs_hash.as_ref().map(|_| now);
        if self.refs_hash.is_none()
            || (self.refs_hash == self.archived_refs_hash
                && archive::settings().is_ok_and(|cfg| cfg.same_target(self)))
        {
            // Git cannot bundle an empty repository. Also cancel a pending
            // retry if changes were reverted to the last successful snapshot.
            self.pending_since = None;
            self.sending_since = None;
            self.status.last_error = None;
            self.retry_after = None;
        } else {
            self.pending_since.get_or_insert(now);
        }
    }
    fn public(&self, p: &Policy, host: &str, slug: &str, settings: &archive::Settings) -> Value {
        let url = format!("https://{host}/actions/{slug}.bundle");
        let workflow = include_str!("workflow.yml").replace("__PUSH_URL__", &url);
        let mut v = json!({
            "slug": slug, "mode": p.mode, "github_repo": self.github_repo,
            "has_token": self.token_hash.is_some() && self.epoch == p.epoch && !p.epoch.is_empty(),
            "has_data": self.status.last_push_at.is_some(), "pending": settings.pending_since(self).is_some(),
            "local_url": format!("https://git@{host}/{slug}.git"),
            "actions_url": url, "workflow": workflow
        });
        v.as_object_mut()
            .unwrap()
            .extend(json!(&self.status).as_object().unwrap().clone());
        v
    }
    fn issue(mut self, p: &Policy, dir: &FsPath, host: &str, slug: &str) -> Result {
        if p.mode == Mode::Actions && self.github_repo.is_empty() {
            return Err(bad("请先绑定 GitHub 仓库"));
        }
        self.epoch.clone_from(&p.epoch);
        let settings = archive::settings()?;
        let token = format!("qgit_{}", random());
        self.token_hash = Some(sha256_hex(&token));
        self.save(dir)?;
        Ok(private_response(
            json!({"token":token,"repo":self.public(p,host,slug,&settings)}),
        ))
    }
}
async fn status(_: AuthUser, State(s): State<Shared>) -> Result {
    let p = policy()?;
    let host = host(&s);
    let settings = archive::settings()?;
    let repos = slugs()?
        .into_iter()
        .map(|slug| Ok(Repo::load(&repo_dir(&slug)?)?.public(&p, &host, &slug, &settings)))
        .collect::<Result<Vec<_>>>()?;
    Ok(private_response(
        json!({"mode":p.mode,"host":host,"storage":settings.public(),"repos":repos}),
    ))
}
#[derive(Deserialize)]
struct Create {
    slug: String,
    #[serde(flatten)]
    source: Source,
}
async fn create(_: AuthUser, State(s): State<Shared>, Json(input): Json<Create>) -> Result {
    let (_policy, p) = issuance_policy()?;
    let source = input.source.validate()?;
    if source.mode != p.mode {
        return Err(ApiError::conflict("推送方式已变化，请刷新页面"));
    }
    let dir = repo_dir(&input.slug)?;
    directory(&dir)?;
    let _lock = lock(&dir.join("write.lock"))?;
    if dir.join("repo.json").exists() {
        return Err(ApiError::conflict("仓库已存在"));
    }
    Repo {
        github_repo: source.github_repo,
        ..Repo::default()
    }
    .issue(&p, &dir, &host(&s), &input.slug)
}
fn edit(slug: &str) -> Result<(File, PathBuf, Repo)> {
    let dir = repo_dir(slug)?;
    if !dir.is_dir() {
        return Err(ApiError::not_found("仓库不存在"));
    }
    let guard = lock(&dir.join("write.lock"))?;
    let repo = Repo::load(&dir)?;
    Ok((guard, dir, repo))
}
async fn change(
    _: AuthUser,
    State(s): State<Shared>,
    Path(slug): Path<String>,
    Json(input): Json<Source>,
) -> Result {
    let (_guard, dir, mut repo) = edit(&slug)?;
    let (_policy, p) = issuance_policy()?;
    if p.mode != Mode::Actions || input.mode != p.mode {
        return Err(ApiError::conflict("请先切换全站推送方式"));
    }
    repo.github_repo = input.validate()?.github_repo;
    repo.issue(&p, &dir, &host(&s), &slug)
}
async fn rotate(_: AuthUser, State(s): State<Shared>, Path(slug): Path<String>) -> Result {
    let (_guard, dir, repo) = edit(&slug)?;
    let (_policy, p) = issuance_policy()?;
    repo.issue(&p, &dir, &host(&s), &slug)
}
async fn revoke(_: AuthUser, State(s): State<Shared>, Path(slug): Path<String>) -> Result {
    let (_guard, dir, mut repo) = edit(&slug)?;
    repo.token_hash = None;
    repo.save(&dir)?;
    Ok(private_response(repo.public(
        &policy()?,
        &host(&s),
        &slug,
        &archive::settings()?,
    )))
}

pub(crate) use archive::{run_pending, schedule_summary};
pub fn start(s: Shared) {
    tokio::spawn(async move {
        loop {
            match archive::tick().await {
                Ok(0) => (),
                Ok(count) => {
                    crate::operations::record_job(
                        &s,
                        "git",
                        "auto",
                        true,
                        &format!("已归档 {count} 个变更仓库"),
                    )
                    .await
                }
                Err(error) => {
                    tracing::warn!(?error, "检查 Git 备份计划失败");
                    crate::operations::record_job(
                        &s,
                        "git",
                        "auto",
                        false,
                        "请检查 Git 仓库与对象存储配置",
                    )
                    .await;
                    crate::operations::alert(
                        &s,
                        "backup_git_failed",
                        "Git 自动归档失败",
                        "请检查 Git 仓库与对象存储配置",
                    )
                    .await;
                }
            }
            tokio::time::sleep(Duration::from_secs(60)).await;
        }
    });
}
