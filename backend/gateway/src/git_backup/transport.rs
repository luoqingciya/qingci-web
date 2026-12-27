use super::*;
use axum::{
    body::Body,
    extract::Query,
    http::{HeaderMap, HeaderValue},
};
use base64::{engine::general_purpose::STANDARD, Engine};
use futures_util::StreamExt;
use subtle::ConstantTimeEq;
use tokio::{
    io::{AsyncSeekExt, AsyncWriteExt},
    sync::Semaphore,
};

static INCOMING: Semaphore = Semaphore::const_new(2);

fn token(headers: &HeaderMap, mode: Mode) -> Option<String> {
    let raw = headers.get(header::AUTHORIZATION)?.to_str().ok()?;
    let (kind, value) = raw.split_once(' ')?;
    let pass = match mode {
        Mode::Local if kind.eq_ignore_ascii_case("basic") => {
            let pair = String::from_utf8(STANDARD.decode(value).ok()?).ok()?;
            pair.strip_prefix("git:")?.to_owned()
        }
        Mode::Actions if kind.eq_ignore_ascii_case("bearer") => value.to_owned(),
        _ => return None,
    };
    Some(sha256_hex(&pass))
}

fn authorized(repo: &Repo, p: &Policy, mode: Mode, digest: &str) -> bool {
    mode == p.mode
        && !p.epoch.is_empty()
        && repo.epoch == p.epoch
        && repo
            .token_hash
            .as_ref()
            .is_some_and(|h| bool::from(h.as_bytes().ct_eq(digest.as_bytes())))
}
fn challenge(mode: Mode) -> Response {
    let method = if mode == Mode::Local {
        "Basic realm=\"Git backup\""
    } else {
        "Bearer realm=\"Git backup\""
    };
    (
        StatusCode::UNAUTHORIZED,
        [
            (header::WWW_AUTHENTICATE, method),
            (header::CACHE_CONTROL, "no-store"),
        ],
        "Push credential required",
    )
        .into_response()
}
fn packet(content_type: &'static str, bytes: Vec<u8>) -> Response {
    (
        [
            (header::CONTENT_TYPE, content_type),
            (header::CACHE_CONTROL, "no-store"),
        ],
        bytes,
    )
        .into_response()
}

#[derive(Deserialize)]
pub(super) struct Service {
    service: Option<String>,
}
pub(super) async fn advertise(
    Path(name): Path<String>,
    Query(query): Query<Service>,
    headers: HeaderMap,
) -> Result {
    if query.service.as_deref() != Some("git-receive-pack") {
        return Err(ApiError::forbidden("只允许推送"));
    }
    let Some(slug) = name.strip_suffix(".git").filter(|slug| valid_slug(slug)) else {
        return Ok(StatusCode::NOT_FOUND.into_response());
    };
    let Some(digest) = token(&headers, Mode::Local) else {
        return Ok(challenge(Mode::Local));
    };
    let dir = repo_dir(slug)?;
    let Ok(repo) = Repo::load(&dir) else {
        return Ok(challenge(Mode::Local));
    };
    if !authorized(&repo, &policy()?, Mode::Local, &digest) {
        return Ok(challenge(Mode::Local));
    }
    let _slot = INCOMING.try_acquire().map_err(|_| busy())?;
    let (_guard, dir, repo) = edit(slug)?;
    let (_shared, p) = read_policy()?;
    if !authorized(&repo, &p, Mode::Local, &digest) {
        return Ok(challenge(Mode::Local));
    }
    let path = git::mirror(&dir).await?;
    Ok(packet(
        "application/x-git-receive-pack-advertisement",
        git::advertise(&path).await?,
    ))
}

fn busy() -> ApiError {
    ApiError::new(
        StatusCode::TOO_MANY_REQUESTS,
        10429,
        "接收任务繁忙，请稍后重试",
    )
}

pub(super) async fn receive(Path(name): Path<String>, headers: HeaderMap, body: Body) -> Result {
    if headers.get(header::CONTENT_TYPE)
        != Some(&HeaderValue::from_static(
            "application/x-git-receive-pack-request",
        ))
    {
        return Ok(StatusCode::UNSUPPORTED_MEDIA_TYPE.into_response());
    }
    upload(Mode::Local, name.strip_suffix(".git"), None, headers, body).await
}
pub(super) async fn actions(
    State(s): State<Shared>,
    Path(name): Path<String>,
    headers: HeaderMap,
    body: Body,
) -> Result {
    upload(
        Mode::Actions,
        name.strip_suffix(".bundle"),
        Some(host(&s)),
        headers,
        body,
    )
    .await
}

pub(super) async fn upload(
    mode: Mode,
    slug: Option<&str>,
    host: Option<String>,
    headers: HeaderMap,
    body: Body,
) -> Result {
    let Some(slug) = slug.filter(|slug| valid_slug(slug)) else {
        return Ok(StatusCode::NOT_FOUND.into_response());
    };
    let Some(digest) = token(&headers, mode) else {
        return Ok(challenge(mode));
    };
    let dir = repo_dir(slug)?;
    let Ok(repo) = Repo::load(&dir) else {
        return Ok(challenge(mode));
    };
    if !authorized(&repo, &policy()?, mode, &digest) {
        return Ok(challenge(mode));
    }
    let permit = INCOMING.try_acquire().map_err(|_| busy())?;
    if let Some(host) = host {
        let jwt = headers
            .get("x-github-oidc")
            .and_then(|h| h.to_str().ok())
            .unwrap_or_default();
        oidc::check(
            jwt,
            &repo.github_repo,
            &format!("https://{host}/actions/{slug}.bundle"),
        )
        .await?;
    }
    if headers
        .get(header::CONTENT_LENGTH)
        .and_then(|h| h.to_str().ok())
        .and_then(|n| n.parse::<u64>().ok())
        .is_some_and(|n| n > git::MAX_BYTES)
    {
        return Err(too_large());
    }
    let file = tokio::time::timeout(Duration::from_secs(900), stage(&dir, body))
        .await
        .map_err(|_| bad("推送超时"))??;
    let slug = slug.to_owned();
    tokio::spawn(async move {
        let _permit = permit;
        let (_guard, dir, mut repo) = edit(&slug)?;
        let (_shared, p) = read_policy()?;
        // The administrator may have switched source or revoked this credential during upload.
        if !authorized(&repo, &p, mode, &digest) {
            return Ok(challenge(mode));
        }
        let path = git::mirror(&dir).await?;
        repo.receiving = true;
        repo.save(&dir)?;
        let response = match mode {
            Mode::Local => git::receive(&path, file)
                .await
                .map(|data| packet("application/x-git-receive-pack-result", data)),
            Mode::Actions => git::import(&path, &file)
                .await
                .map(|()| private_response(json!({"accepted":true}))),
        };
        reconcile(&dir, &mut repo).await?;
        response
    })
    .await
    .map_err(io)?
}
pub(super) async fn reconcile(dir: &FsPath, repo: &mut Repo) -> Result<()> {
    let refs = git::refs(&dir.join("mirror.git")).await?;
    let hash = (!refs.is_empty()).then(|| hex::encode(openssl::sha::sha256(&refs)));
    if repo.refs_hash != hash {
        let now = Utc::now();
        if hash.is_some() {
            repo.pending_since.get_or_insert(now);
            repo.status.last_push_at = Some(now);
        } else {
            // The last branch/tag was deleted. Keep the last S3 receipt but
            // don't schedule an empty bundle that Git would refuse to create.
            repo.pending_since = None;
            repo.status.last_push_at = None;
            repo.status.last_error = None;
            repo.retry_after = None;
        }
        repo.refs_hash = hash;
    }
    repo.receiving = false;
    repo.save(dir)
}
fn too_large() -> ApiError {
    ApiError::new(
        StatusCode::PAYLOAD_TOO_LARGE,
        10413,
        "单次推送不能超过 512 MiB",
    )
}
async fn stage(dir: &FsPath, body: Body) -> Result<NamedTempFile> {
    let (file, name) = NamedTempFile::new_in(dir).map_err(io)?.into_parts();
    let mut file = tokio::fs::File::from_std(file);
    let mut stream = body.into_data_stream();
    let mut total = 0;
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|_| bad("接收推送时连接已中断"))?;
        total += chunk.len() as u64;
        if total > git::MAX_BYTES {
            return Err(too_large());
        }
        file.write_all(&chunk).await.map_err(io)?;
    }
    if total == 0 {
        return Err(bad("推送内容为空"));
    }
    file.flush().await.map_err(io)?;
    file.rewind().await.map_err(io)?;
    Ok(NamedTempFile::from_parts(file.into_std().await, name))
}
