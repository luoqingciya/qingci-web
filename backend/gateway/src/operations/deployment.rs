//! Only read the host's bounded, public deployment manifest. No Docker socket or deployment credentials.
use super::*;
use serde::Serialize;
use std::{path::Path, time::Instant};
use tokio::io::AsyncReadExt;

pub(super) fn router() -> Router<Shared> {
    Router::new()
        .route("/ops/deployment", get(deployment))
        .route("/ops/deployment/check", post(check))
}

#[derive(Default, Deserialize, Serialize)]
struct Deployment {
    current: String,
    previous: Option<String>,
    updated_at: Option<String>,
    status: Option<String>,
    #[serde(default)]
    snapshots: Vec<Snapshot>,
    last_restore: Option<Run>,
    last_drill: Option<Run>,
}
#[derive(Deserialize, Serialize)]
struct Snapshot {
    id: String,
    version: String,
    kind: String,
    size_bytes: u64,
    created_at: String,
    verified_at: Option<String>,
    integrity: String,
}
#[derive(Deserialize, Serialize)]
struct Run {
    version: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    kind: Option<String>,
    at: String,
    status: String,
}
const CURRENT: &str = concat!("v", env!("CARGO_PKG_VERSION"));
const LIMIT: u64 = 512 * 1024;

async fn manifest(path: &Path) -> Option<Deployment> {
    let meta = tokio::fs::symlink_metadata(path).await.ok()?;
    if !meta.is_file() || meta.len() > LIMIT {
        return None;
    }
    let mut bytes = Vec::new();
    tokio::fs::File::open(path)
        .await
        .ok()?
        .take(LIMIT)
        .read_to_end(&mut bytes)
        .await
        .ok()?;
    let mut info: Deployment = serde_json::from_slice(&bytes).ok()?;
    if info.current != CURRENT
        || info
            .previous
            .as_deref()
            .is_some_and(|v| !valid_tag(v) || v == CURRENT)
    {
        info.previous = None;
    }
    Some(info)
}
async fn deployment(_: AuthUser) -> ResultJson {
    let path = std::env::var_os("QINGCI_OPS_STATUS_FILE")
        .unwrap_or_else(|| "/run/qingci-ops/status.json".into());
    let mut info = manifest(Path::new(&path)).await.unwrap_or_default();
    info.current = CURRENT.to_owned();
    Ok(ok(json!(info)))
}
fn valid_tag(tag: &str) -> bool {
    let Some(raw) = tag.strip_prefix('v') else {
        return false;
    };
    raw.split('.').count() == 3
        && raw
            .split('.')
            .all(|n| n.parse::<u32>().is_ok_and(|v| v.to_string() == n))
}

fn release(raw: &Value) -> ResultValue {
    let tag = val(&raw["tag_name"]);
    if !valid_tag(tag) || boolean(&raw["draft"]) || boolean(&raw["prerelease"]) {
        return Err(bad("未找到正式版"));
    }
    Ok(
        json!({"version":tag,"name":val(&raw["name"]).chars().take(150).collect::<String>(),
        "notes":val(&raw["body"]).chars().take(16000).collect::<String>(),
        "url":format!("https://github.com/luoqingciya/qingci-web/releases/tag/{tag}"),
        "checked_at":Utc::now()}),
    )
}

// Explicit admin action only. An offline installation never needs this request.
static CACHE: Mutex<Option<(Instant, Value)>> = Mutex::const_new(None);
async fn check(_: AuthUser, State(s): State<Shared>) -> ResultJson {
    let mut cached = CACHE.lock().await;
    if let Some((_, info)) = cached
        .as_ref()
        .filter(|(at, _)| at.elapsed().as_secs() < 600)
    {
        return Ok(ok(info.clone()));
    }
    let mut resp = s
        .http_client
        .get("https://api.github.com/repos/luoqingciya/qingci-web/releases/latest")
        .header("User-Agent", "qingci-web-release-check")
        .timeout(Duration::from_secs(8))
        .send()
        .await
        .and_then(reqwest::Response::error_for_status)
        .map_err(|_| bad("无法查询 GitHub 正式版，请稍后重试或手动查看发布页"))?;
    let mut bytes = Vec::new();
    while let Some(chunk) = resp.chunk().await.map_err(|_| bad("读取发布信息失败"))? {
        if bytes.len() + chunk.len() > LIMIT as usize {
            return Err(bad("发布信息过长"));
        }
        bytes.extend_from_slice(&chunk);
    }
    let info = release(&serde_json::from_slice(&bytes).map_err(|_| bad("发布信息格式错误"))?)?;
    *cached = Some((Instant::now(), info.clone()));
    Ok(ok(info))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_stable_release_and_canonical_url() {
        assert!(release(&json!({"tag_name":"v1.2.3-rc"})).is_err());
        assert!(release(&json!({"tag_name":"v1.2.3","draft":true})).is_err());
        let info =
            release(&json!({"tag_name":"v2.10.0","html_url":"https://example.test"})).unwrap();
        assert_eq!(
            info["url"],
            "https://github.com/luoqingciya/qingci-web/releases/tag/v2.10.0"
        );
    }
    #[tokio::test]
    async fn stale_manifest_does_not_advertise_rollback_or_unknown_fields() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("status.json");
        assert!(manifest(&path).await.is_none());
        std::fs::write(
            &path,
            r#"{"current":"v0.1.0","previous":"v0.0.9","password":"hidden"}"#,
        )
        .unwrap();
        let info = manifest(&path).await.unwrap();
        assert!(info.previous.is_none());
        assert!(!json!(info).to_string().contains("hidden"));
    }
}
