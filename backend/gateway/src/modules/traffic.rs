use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use axum::extract::{MatchedPath, Request, State};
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
const HOURS: usize = 24;

#[derive(Clone, Copy, Default)]
struct Hour {
    id: i64,
    count: u64,
    errors: u64,
    latency_ms: u64,
}

#[derive(Clone, Default)]
struct Counters {
    started_at: i64,
    requests: u64,
    status: [u64; 4],
    latency_ms: u64,
    paths: HashMap<String, u64>,
    hours: [Hour; HOURS],
}

impl Counters {
    fn new() -> Self {
        Self {
            started_at: Utc::now().timestamp(),
            ..Self::default()
        }
    }

    fn update(&mut self, route: &str, status: u16, latency_ms: u64, hour: i64) {
        self.requests += 1;
        self.latency_ms += latency_ms;
        if let code @ 2..=5 = status / 100 {
            self.status[usize::from(code - 2)] += 1;
        }
        if let Some(count) = self.paths.get_mut(route) {
            *count += 1;
        } else if self.paths.len() < MAX_TRACKED_PATHS {
            self.paths.insert(route.to_owned(), 1);
        }

        // A fixed ring avoids allocating formatted timestamps on every request.
        let bucket = &mut self.hours[hour.rem_euclid(HOURS as i64) as usize];
        if bucket.id != hour {
            *bucket = Hour {
                id: hour,
                ..Hour::default()
            };
        }
        bucket.count += 1;
        bucket.errors += u64::from(status >= 400);
        bucket.latency_ms += latency_ms;
    }

    fn hourly(&self, now: i64) -> Vec<Value> {
        (0..HOURS).rev().map(|offset| {
            let id = now - offset as i64;
            let bucket = self.hours[id.rem_euclid(HOURS as i64) as usize];
            let value = if bucket.id == id { bucket } else { Hour::default() };
            let hour = chrono::DateTime::from_timestamp(id * 3600, 0)
                .expect("valid UTC hour").format("%Y-%m-%d %H:00").to_string();
            json!({ "hour": hour, "count": value.count, "errors": value.errors, "latency_ms": value.latency_ms })
        }).collect()
    }
}

pub struct TrafficTracker {
    inner: Mutex<Counters>,
    pub(crate) protection: crate::protection::Protection,
}

impl Default for TrafficTracker {
    fn default() -> Self {
        Self::new()
    }
}

impl TrafficTracker {
    pub fn new() -> Self {
        Self {
            inner: Mutex::new(Counters::new()),
            protection: Default::default(),
        }
    }

    fn record(&self, route: &str, status: u16, latency_ms: u64) {
        let mut counters = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        counters.update(
            route,
            status,
            latency_ms,
            Utc::now().timestamp().div_euclid(3600),
        );
    }

    pub fn summary(&self) -> Value {
        // Release the lock before sorting paths, formatting hours and serializing.
        let snapshot = self.inner.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let hourly = snapshot.hourly(Utc::now().timestamp().div_euclid(3600));
        let avg_latency_ms =
            (snapshot.latency_ms as f64 / snapshot.requests.max(1) as f64 * 10.0).round() / 10.0;
        let mut paths: Vec<_> = snapshot.paths.into_iter().collect();
        paths.sort_unstable_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        let top_paths: Vec<_> = paths
            .into_iter()
            .take(12)
            .map(|(path, count)| json!({"path":path, "count":count}))
            .collect();
        json!({
            "started_at": chrono::DateTime::from_timestamp(snapshot.started_at,0),
            "total_requests": snapshot.requests,
            "status_2xx": snapshot.status[0],
            "status_3xx": snapshot.status[1],
            "status_4xx": snapshot.status[2],
            "status_5xx": snapshot.status[3],
            "avg_latency_ms": avg_latency_ms,
            "top_paths": top_paths,
            "hourly": hourly,
        })
    }

    pub fn reset(&self) {
        *self.inner.lock().unwrap_or_else(|e| e.into_inner()) = Counters::new();
    }
}

pub async fn traffic_middleware(
    State(state): State<Arc<AppState>>,
    req: Request,
    next: Next,
) -> Response {
    // Route templates group dynamic IDs and never contain exam or share tokens.
    // Do not fall back to the raw URI, even for unmatched requests.
    let route = req.extensions().get::<MatchedPath>().cloned();
    let path = route.as_ref().map_or("[unmatched]", MatchedPath::as_str);
    let skip = path == "/healthz"
        || matches!(
            path.strip_prefix(crate::API_V1),
            Some("/gateway/health" | "/gateway/auth/verify" | "/health" | "/health/db")
        );
    let start = Instant::now();
    let request_id = crate::crypto::random_code(20);
    let ip = crate::identity::client_ip(req.extensions(), req.headers());
    let mut resp = match state
        .traffic
        .protection
        .check(path, req.uri().query(), req.headers(), ip)
    {
        Some(rejection) => rejection,
        None => next.run(req).await,
    };
    resp.headers_mut().insert(
        "x-qingci-runtime",
        axum::http::HeaderValue::from_static("rust"),
    );
    resp.headers_mut()
        .insert("x-request-id", request_id.parse().expect("ASCII id"));
    let elapsed_ms = start.elapsed().as_millis() as u64;
    if resp.status().is_server_error() || (!skip && elapsed_ms >= 1000) {
        tracing::warn!(%request_id,route=path,status=resp.status().as_u16(),elapsed_ms,"网关请求异常或耗时过长");
    }
    // Keep the diagnostic endpoints visible in traffic logs, but avoid measuring the dashboard itself.
    if !skip
        && !matches!(
            path.strip_prefix(crate::API_V1),
            Some("/ops/performance" | "/system/status" | "/search/status" | "/analytics/vitals")
        )
    {
        state.monitor.record(
            path,
            resp.status().as_u16(),
            elapsed_ms.min(u32::MAX as u64) as u32,
        );
    }
    if !skip {
        state
            .traffic
            .record(path, resp.status().as_u16(), elapsed_ms);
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
    state.monitor.reset();
    ok(state.traffic.summary())
}

#[cfg(test)]
mod tests {
    use super::{Counters, TrafficTracker};

    #[test]
    fn hourly_ring_ignores_expired_slots_and_fills_gaps() {
        let mut counters = Counters::new();
        counters.update("/a", 503, 60, 1);
        counters.update("/b", 302, 3, 2);
        counters.update("/a", 200, 2, 25);
        let hours = counters.hourly(25);
        assert_eq!(hours[0]["count"], 1);
        assert_eq!(hours[23]["errors"], 0);
        assert_eq!(hours[23]["latency_ms"], 2);
        assert_eq!(counters.status, [1, 1, 0, 1]);
        assert_eq!(counters.paths["/a"], 2);
        assert!(counters.hourly(49).iter().all(|h| h["count"] == 0));
    }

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
