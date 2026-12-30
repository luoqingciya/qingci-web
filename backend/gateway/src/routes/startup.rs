//! Only the two anonymous, host-independent site settings are shared.
//! One bounded snapshot per gateway. Never use this for authorization.
use super::home;
use crate::{
    crypto::sha256_bytes_hex,
    modules::portal::try_read_modules,
    response::{ok, ApiError},
    AppState,
};
use axum::{
    body::Bytes,
    extract::{Path, State},
    http::{header, HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use serde_json::{json, Value};
use std::{
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc,
    },
    time::{Duration, Instant},
};
use tokio::sync::Mutex;
mod pictures;

#[derive(Default)]
pub(crate) struct Cache {
    entry: Mutex<Option<Entry>>,
    epoch: AtomicU64,
    hits: AtomicU64,
    misses: AtomicU64,
    evictions: AtomicU64,
    pictures: Arc<Mutex<Option<pictures::Snapshot>>>,
}
#[derive(Clone)]
struct Entry {
    epoch: u64,
    at: Instant,
    etag: String,
    body: Bytes,
    picture: Option<String>,
}
const TTL: Duration = Duration::from_secs(20);
impl Cache {
    pub(crate) fn invalidate(&self) {
        self.epoch.fetch_add(1, Ordering::Release);
    }
    pub(crate) fn stats(&self) -> Value {
        let bytes = self
            .entry
            .try_lock()
            .ok()
            .map(|slot| slot.as_ref().map_or(0, |e| e.body.len()));
        let images = self
            .pictures
            .try_lock()
            .ok()
            .map(|p| p.as_ref().map_or(0, |v| v.bytes()));
        json!({"hits":self.hits.load(Ordering::Relaxed),"misses":self.misses.load(Ordering::Relaxed),"evictions":self.evictions.load(Ordering::Relaxed),"bytes":bytes,"image_bytes":images,"ttl":TTL.as_secs()})
    }
    async fn read(&self, s: &Arc<AppState>) -> Result<Entry, ApiError> {
        let mut slot = self.entry.lock().await;
        let epoch = self.epoch.load(Ordering::Acquire);
        if let Some(e) = slot
            .as_ref()
            .filter(|e| e.epoch == epoch && e.at.elapsed() < TTL)
        {
            self.hits.fetch_add(1, Ordering::Relaxed);
            return Ok(e.clone());
        }
        self.misses.fetch_add(1, Ordering::Relaxed);
        let config = home::public_config(s).await?;
        let picture = config["theme"]["background_image"]
            .as_str()
            .and_then(pictures::site_path)
            .map(str::to_owned);
        let modules = try_read_modules(s).await?;
        let bytes = serde_json::to_vec(&ok(json!({"config":config,"modules":modules})).0)
            .map_err(|_| ApiError::internal("站点配置序列化失败"))?;
        let item = Entry {
            epoch,
            at: Instant::now(),
            etag: format!("W/\"{}\"", sha256_bytes_hex(&bytes)),
            body: bytes.into(),
            picture,
        };
        if slot.take().is_some() {
            self.evictions.fetch_add(1, Ordering::Relaxed);
        }
        if item.body.len() <= 512 * 1024 {
            *slot = Some(item.clone());
        }
        Ok(item)
    }
}
fn matches_etag(headers: &HeaderMap, tag: &str) -> bool {
    headers
        .get_all(header::IF_NONE_MATCH)
        .iter()
        .filter_map(|h| h.to_str().ok())
        .flat_map(|v| v.split(','))
        .map(str::trim)
        .any(|s| s == "*" || s.trim_start_matches("W/") == tag.trim_start_matches("W/"))
}
pub(super) async fn bootstrap(
    State(s): State<Arc<AppState>>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    let e = s.startup.read(&s).await?;
    let mut r = if matches_etag(&headers, &e.etag) {
        StatusCode::NOT_MODIFIED.into_response()
    } else {
        ([(header::CONTENT_TYPE, "application/json")], e.body).into_response()
    };
    r.headers_mut()
        .insert(header::ETAG, e.etag.parse().expect("hex etag"));
    r.headers_mut().insert(
        header::CACHE_CONTROL,
        "public, no-cache, must-revalidate".parse().unwrap(),
    );
    Ok(r)
}
pub(crate) async fn warm(s: &Arc<AppState>) {
    if let Ok(entry) = s.startup.read(s).await {
        if let Some(path) = entry.picture {
            let _ = pictures::prepare(s, &path, entry.epoch).await;
        }
    }
}
pub(super) async fn background(
    State(s): State<Arc<AppState>>,
    Path(name): Path<String>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    let e = s.startup.read(&s).await?;
    let path = e
        .picture
        .filter(|p| p.rsplit('/').next() == Some(&name))
        .ok_or_else(|| ApiError::not_found("背景已更新"))?;
    let avif = headers
        .get(header::ACCEPT)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|h| h.split(',').any(|t| t.trim() == "image/avif"));
    let variants = pictures::prepare(&s, &path, e.epoch).await?;
    let (mime, bytes) = variants.select(avif);
    Ok((
        [
            (header::CONTENT_TYPE, mime),
            (header::CACHE_CONTROL, "public, max-age=86400, immutable"),
            (header::VARY, "Accept"),
        ],
        bytes,
    )
        .into_response())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn revalidates_weak_and_multiple() {
        let mut h = HeaderMap::new();
        h.insert(header::IF_NONE_MATCH, "\"foo\", \"bar\"".parse().unwrap());
        assert!(matches_etag(&h, "W/\"bar\""));
        assert!(!matches_etag(&h, "W/\"b\""));
    }
}
