//! The server token grants access to one slot. A GitHub-issued identity must also
//! bind the workflow, repository, event and destination. Never trust JWT-supplied key URLs.
use super::*;
use base64::{engine::general_purpose::URL_SAFE_NO_PAD as B64, Engine};
use openssl::{bn::BigNum, hash::MessageDigest, pkey::PKey, rsa::Rsa, sign::Verifier};
use tokio::sync::Mutex;
use tokio::time::Instant;
const ISSUER: &str = "https://token.actions.githubusercontent.com";
const JWKS: &str = "https://token.actions.githubusercontent.com/.well-known/jwks";

#[derive(Deserialize)]
struct Jwk {
    kid: String,
    kty: String,
    n: String,
    e: String,
}
#[derive(Deserialize)]
struct Keys {
    keys: Vec<Jwk>,
}
#[derive(Deserialize)]
struct Header {
    kid: String,
    alg: String,
}
#[derive(Deserialize)]
struct Claims {
    iss: String,
    aud: String,
    sub: String,
    repository: String,
    event_name: String,
    exp: i64,
    nbf: i64,
    iat: i64,
}

fn denied() -> ApiError {
    ApiError::forbidden("GitHub Actions 身份无效或已过期")
}
fn unavailable() -> ApiError {
    ApiError::new(
        StatusCode::SERVICE_UNAVAILABLE,
        10503,
        "无法获取 GitHub Actions 身份公钥",
    )
}
fn verify(jwt: &str, keys: &Keys, repo: &str, audience: &str, now: i64) -> Option<()> {
    let (signed, sig) = jwt.rsplit_once('.')?;
    let (h, p) = signed.split_once('.')?;
    let header: Header = serde_json::from_slice(&B64.decode(h).ok()?).ok()?;
    if header.alg != "RS256" {
        return None;
    }
    let key = keys
        .keys
        .iter()
        .find(|k| k.kid == header.kid && k.kty == "RSA")?;
    let number = |s: &str| BigNum::from_slice(&B64.decode(s).ok()?).ok();
    let rsa = Rsa::from_public_components(number(&key.n)?, number(&key.e)?).ok()?;
    let key = PKey::from_rsa(rsa).ok()?;
    let mut verifier = Verifier::new(MessageDigest::sha256(), &key).ok()?;
    if !verifier
        .verify_oneshot(&B64.decode(sig).ok()?, signed.as_bytes())
        .ok()?
    {
        return None;
    }
    let c: Claims = serde_json::from_slice(&B64.decode(p).ok()?).ok()?;
    (c.iss == ISSUER
        && c.aud == audience
        && !c.sub.is_empty()
        && c.repository.eq_ignore_ascii_case(repo)
        && matches!(c.event_name.as_str(), "push" | "workflow_dispatch")
        && c.exp > now
        && c.nbf <= now + 30
        && c.iat <= now + 30
        && c.iat >= now - 900)
        .then_some(())
}
async fn fetch() -> Result<Keys> {
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(10))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(io)?;
    let mut response = client.get(JWKS).send().await.map_err(|_| unavailable())?;
    if !response.status().is_success() {
        return Err(unavailable());
    }
    let mut buf = vec![];
    while let Some(b) = response.chunk().await.map_err(|_| unavailable())? {
        if buf.len() + b.len() > 256 * 1024 {
            return Err(unavailable());
        }
        buf.extend_from_slice(&b)
    }
    serde_json::from_slice(&buf).map_err(|_| unavailable())
}
static CACHE: Mutex<Option<(Instant, Keys)>> = Mutex::const_new(None);
pub(super) async fn check(token: &str, repo: &str, url: &str) -> Result<()> {
    if token.is_empty() || token.len() > 16384 {
        return Err(denied());
    }
    let mut cached = CACHE.lock().await;
    if let Some((time, keys)) = &*cached {
        if time.elapsed() < Duration::from_secs(3600) {
            if verify(token, keys, repo, url, Utc::now().timestamp()).is_some() {
                return Ok(());
            }
            if time.elapsed() < Duration::from_secs(60) {
                return Err(denied());
            }
        }
    }
    let keys = fetch().await?;
    let valid = verify(token, &keys, repo, url, Utc::now().timestamp());
    *cached = Some((Instant::now(), keys));
    valid.ok_or_else(denied)
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{body::Body, http::HeaderMap};

    fn identity(event: &str, audience: &str, now: i64) -> (Keys, String) {
        let rsa = Rsa::generate(2048).unwrap();
        let keys = Keys {
            keys: vec![Jwk {
                kid: "test".into(),
                kty: "RSA".into(),
                n: B64.encode(rsa.n().to_vec()),
                e: B64.encode(rsa.e().to_vec()),
            }],
        };
        let private = PKey::from_rsa(rsa).unwrap();
        let header = B64.encode(br#"{"kid":"test","alg":"RS256"}"#);
        let payload = B64.encode(json!({
            "iss": ISSUER, "aud": audience, "sub": "repo:org/demo:ref:refs/heads/main",
            "repository": "org/demo", "event_name": event, "iat": now, "nbf": now, "exp": now + 300
        }).to_string());
        let raw = format!("{header}.{payload}");
        let sig = openssl::sign::Signer::new(MessageDigest::sha256(), &private)
            .unwrap()
            .sign_oneshot_to_vec(raw.as_bytes())
            .unwrap();
        (keys, format!("{raw}.{}", B64.encode(sig)))
    }

    #[test]
    fn action_requires_valid_identity_and_exact_destination() {
        let (keys, token) = identity("push", "target", 100);
        assert!(verify(&token, &keys, "Org/Demo", "target", 200).is_some());
        assert!(verify(&token, &keys, "org/fork", "target", 200).is_none());
        assert!(verify(&token, &keys, "org/demo", "other", 200).is_none());
        assert!(verify(&token, &keys, "org/demo", "target", 400).is_none());
        assert!(verify(&(token + "x"), &keys, "org/demo", "target", 200).is_none());
        let (keys, token) = identity("pull_request", "target", 100);
        assert!(verify(&token, &keys, "org/demo", "target", 200).is_none());
    }

    #[tokio::test]
    async fn signed_workflow_stages_only_the_bound_repository() {
        // Run the actual collection step against a local repository. Git is
        // restricted to file transports, including if the template changes.
        let step = include_str!("workflow.yml")
            .split_once("run: |\n")
            .unwrap()
            .1
            .lines()
            .map_while(|s| s.strip_prefix("          "))
            .collect::<Vec<_>>()
            .join("\n");
        let src = root().join("source");
        let prepare = r#"
            set -eu
            git init --template= -q -b main source
            git -C source -c user.name=Test -c user.email=test@example.invalid commit -q --allow-empty -m main
            git -C source branch other
            git -C source tag v1
            git config --global url."$PWD/source".insteadOf https://github.com/org/demo.git
        "#;
        let result = tokio::process::Command::new("bash")
            .env_clear()
            .env("PATH", "/usr/local/bin:/usr/bin:/bin")
            .env("HOME", root())
            .env("GIT_ALLOW_PROTOCOL", "file")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("RUNNER_TEMP", root())
            .env("GITHUB_REPOSITORY", "org/demo")
            .env("GH_TOKEN", "fixture")
            .current_dir(root())
            .args(["-c", &format!("{prepare}\n{step}")])
            .output()
            .await
            .unwrap();
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        let bundle = fs::read(root().join("backup.bundle")).unwrap();
        let (keys, token) = identity(
            "workflow_dispatch",
            "https://git.test/actions/demo.bundle",
            Utc::now().timestamp(),
        );
        *CACHE.lock().await = Some((Instant::now(), keys));
        let mut headers = HeaderMap::new();
        headers.insert("x-github-oidc", token.parse().unwrap());
        headers.insert(header::AUTHORIZATION, "Bearer fixture".parse().unwrap());
        let send = || {
            transport::upload(
                Mode::Actions,
                Some("demo"),
                Some("git.test".into()),
                headers.clone(),
                Body::from(bundle.clone()),
            )
        };
        let dir = repo_dir("demo").unwrap();
        directory(&dir).unwrap();
        let mut repo = Repo {
            github_repo: "wrong/project".into(),
            epoch: issuance_policy().unwrap().1.epoch,
            token_hash: Some(sha256_hex("fixture")),
            pending_since: None,
            retry_after: None,
            receiving: false,
            refs_hash: None,
            status: Status::default(),
        };
        repo.save(&dir).unwrap();
        assert_eq!(
            send().await.unwrap_err().into_response().status(),
            StatusCode::FORBIDDEN
        );
        assert!(!dir.join("mirror.git").exists());
        repo.github_repo = "org/demo".into();
        repo.save(&dir).unwrap();
        assert_eq!(send().await.unwrap().status(), StatusCode::OK);
        let mirror = dir.join("mirror.git");
        assert_eq!(
            git::refs(&mirror).await.unwrap(),
            git::refs(&src).await.unwrap()
        );
        let mut stored = Repo::load(&dir).unwrap();
        assert!(stored.pending_since.is_some() && !stored.receiving);

        // An interrupted push has already updated Git but not its metadata.
        stored.pending_since = None;
        stored.refs_hash = None;
        stored.receiving = true;
        stored.save(&dir).unwrap();
        archive::tick().await.unwrap();
        let recovered = Repo::load(&dir).unwrap();
        assert!(recovered.pending_since.is_some() && !recovered.receiving);
    }
}
