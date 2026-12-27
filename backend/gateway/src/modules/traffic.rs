use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, RwLock};
use std::time::Instant;

use axum::body::Body;
use axum::extract::{Request, State};
use axum::middleware::Next;
use axum::response::Response;
use axum::routing::{get, post};
use axum::{Json, Router};
use chrono::Utc;
use serde_json::{json, Value};

use crate::auth::AuthUser;
use crate::response::ok;
use crate::AppState;

const MAX_TRACKED_PATHS: usize = 512;

#[derive(Default)]
struct InnerTraffic {
    paths: HashMap<String, u64>,
    hourly: HashMap<String, (u64, u64, u64)>,
}

pub struct TrafficTracker {
    started_at: AtomicU64,
    total_requests: AtomicU64,
    status_2xx: AtomicU64,
    status_3xx: AtomicU64,
    status_4xx: AtomicU64,
    status_5xx: AtomicU64,
    total_latency_ms: AtomicU64,
    inner: RwLock<InnerTraffic>,
}

impl Default for TrafficTracker {
    fn default() -> Self {
        Self::new()
    }
}

impl TrafficTracker {
    pub fn new() -> Self {
        Self {
            started_at: AtomicU64::new(Utc::now().timestamp() as u64),
            total_requests: AtomicU64::new(0),
            status_2xx: AtomicU64::new(0),
            status_3xx: AtomicU64::new(0),
            status_4xx: AtomicU64::new(0),
            status_5xx: AtomicU64::new(0),
            total_latency_ms: AtomicU64::new(0),
            inner: RwLock::new(InnerTraffic::default()),
        }
    }

    pub fn record(&self, raw_path: &str, status: u16, latency_ms: u64) {
        self.total_requests.fetch_add(1, Ordering::Relaxed);
        self.total_latency_ms
            .fetch_add(latency_ms, Ordering::Relaxed);
        match status {
            200..=299 => {
                self.status_2xx.fetch_add(1, Ordering::Relaxed);
            }
            300..=399 => {
                self.status_3xx.fetch_add(1, Ordering::Relaxed);
            }
            400..=499 => {
                self.status_4xx.fetch_add(1, Ordering::Relaxed);
            }
            500..=599 => {
                self.status_5xx.fetch_add(1, Ordering::Relaxed);
            }
            _ => {}
        }

        let norm = normalize_path(raw_path);
        let hour_key = Utc::now().format("%Y-%m-%d %H:00").to_string();

        if let Ok(mut guard) = self.inner.write() {
            if guard.paths.len() < MAX_TRACKED_PATHS || guard.paths.contains_key(&norm) {
                *guard.paths.entry(norm).or_insert(0) += 1;
            }
            let bucket = guard.hourly.entry(hour_key).or_default();
            bucket.0 += 1;
            bucket.1 += u64::from(status >= 400);
            bucket.2 += latency_ms;
            if guard.hourly.len() > 48 {
                let mut keys: Vec<String> = guard.hourly.keys().cloned().collect();
                keys.sort();
                let drop_n = keys.len().saturating_sub(24);
                for k in keys.into_iter().take(drop_n) {
                    guard.hourly.remove(&k);
                }
            }
        }
    }

    pub fn summary(&self) -> Value {
        let total = self.total_requests.load(Ordering::Relaxed);
        let total_ms = self.total_latency_ms.load(Ordering::Relaxed);
        let avg_latency_ms = if total > 0 {
            (total_ms as f64 / total as f64 * 10.0).round() / 10.0
        } else {
            0.0
        };

        let (top_paths, hourly) = match self.inner.read() {
            Ok(guard) => {
                let mut paths: Vec<(String, u64)> =
                    guard.paths.iter().map(|(k, v)| (k.clone(), *v)).collect();
                paths.sort_by_key(|a| std::cmp::Reverse(a.1));
                paths.truncate(12);
                let top_json: Vec<Value> = paths
                    .into_iter()
                    .map(|(path, count)| json!({ "path": path, "count": count }))
                    .collect();

                let now = Utc::now();
                let hourly_json: Vec<Value> = (0..24).rev().map(|offset| {
                    let hour = (now - chrono::Duration::hours(offset)).format("%Y-%m-%d %H:00").to_string();
                    let (count, errors, latency_ms) = guard.hourly.get(&hour).copied().unwrap_or_default();
                    json!({ "hour": hour, "count": count, "errors": errors, "latency_ms": latency_ms })
                }).collect();
                (top_json, hourly_json)
            }
            Err(_) => (Vec::new(), Vec::new()),
        };

        json!({
            "started_at": chrono::DateTime::from_timestamp(self.started_at.load(Ordering::Relaxed) as i64,0),
            "total_requests": total,
            "status_2xx": self.status_2xx.load(Ordering::Relaxed),
            "status_3xx": self.status_3xx.load(Ordering::Relaxed),
            "status_4xx": self.status_4xx.load(Ordering::Relaxed),
            "status_5xx": self.status_5xx.load(Ordering::Relaxed),
            "avg_latency_ms": avg_latency_ms,
            "top_paths": top_paths,
            "hourly": hourly,
        })
    }

    pub fn reset(&self) {
        self.started_at
            .store(Utc::now().timestamp() as u64, Ordering::Relaxed);
        self.total_requests.store(0, Ordering::Relaxed);
        self.status_2xx.store(0, Ordering::Relaxed);
        self.status_3xx.store(0, Ordering::Relaxed);
        self.status_4xx.store(0, Ordering::Relaxed);
        self.status_5xx.store(0, Ordering::Relaxed);
        self.total_latency_ms.store(0, Ordering::Relaxed);
        if let Ok(mut guard) = self.inner.write() {
            guard.paths.clear();
            guard.hourly.clear();
        }
    }
}

fn normalize_path(path: &str) -> String {
    let base = path.split('?').next().unwrap_or(path);
    if base.len() > 80 {
        base.chars().take(80).collect()
    } else {
        base.to_string()
    }
}

pub async fn traffic_middleware(
    State(state): State<Arc<AppState>>,
    req: Request<Body>,
    next: Next,
) -> Response {
    let path = req.uri().path().to_string();
    let skip = matches!(
        path.strip_prefix(crate::API_V1),
        Some("/gateway/health" | "/gateway/auth/verify" | "/health" | "/health/db")
    );
    let start = Instant::now();
    let mut resp = next.run(req).await;
    resp.headers_mut().insert(
        "x-qingci-runtime",
        axum::http::HeaderValue::from_static("rust"),
    );
    if !skip {
        let elapsed_ms = start.elapsed().as_millis() as u64;
        state
            .traffic
            .record(&path, resp.status().as_u16(), elapsed_ms);
    }
    resp
}

pub fn router() -> Router<Arc<AppState>> {
    Router::new()
        .route("/platform/traffic/summary", get(get_summary))
        .route("/platform/traffic/reset", post(reset_summary))
}

async fn get_summary(_user: AuthUser, State(state): State<Arc<AppState>>) -> Json<Value> {
    ok(state.traffic.summary())
}

async fn reset_summary(_user: AuthUser, State(state): State<Arc<AppState>>) -> Json<Value> {
    state.traffic.reset();
    ok(state.traffic.summary())
}

#[cfg(test)]
mod tests {
    use super::TrafficTracker;

    #[test]
    fn hourly_buckets_count_errors_and_latency_and_reset() {
        let tracker = TrafficTracker::new();
        tracker.record("/home", 200, 3);
        tracker.record("/home", 404, 7);
        tracker.record("/home", 503, 11);
        let summary = tracker.summary();
        let buckets = summary["hourly"].as_array().unwrap();
        assert_eq!(buckets.len(), 24);
        for (key, expected) in [("count", 3), ("errors", 2), ("latency_ms", 21)] {
            let total: u64 = buckets
                .iter()
                .map(|bucket| bucket[key].as_u64().unwrap())
                .sum();
            assert_eq!(total, expected);
        }
        tracker.reset();
        let summary = tracker.summary();
        assert!(summary["started_at"].is_string());
        assert!(summary["hourly"]
            .as_array()
            .unwrap()
            .iter()
            .all(|h| h["count"] == 0 && h["latency_ms"] == 0 && h["errors"] == 0));
    }
}
