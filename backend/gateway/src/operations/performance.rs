//! Bounded, process-local observations. No request paths, visitors or search terms.
use super::*;
use crate::edge::{Driver, EDGE};
use axum::{extract::DefaultBodyLimit, http::StatusCode};
use std::{collections::VecDeque, sync::Mutex as StdMutex};

pub(super) fn router() -> Router<Shared> {
    Router::new().route("/ops/performance", get(report)).route(
        "/analytics/vitals",
        post(vitals).layer(DefaultBodyLimit::max(256)),
    )
}
const WINDOW: i64 = 60;
const BOUNDS: [u32; 30] = [
    0, 1, 2, 4, 8, 12, 16, 25, 40, 50, 70, 100, 125, 150, 200, 250, 300, 400, 500, 750, 1000, 1500,
    2000, 2500, 3000, 4000, 6000, 10000, 30000, 120000,
];
#[derive(Clone, Default)]
struct Histogram {
    counts: [u64; BOUNDS.len()],
    sum: u64,
}
impl Histogram {
    fn add(&mut self, n: u32) {
        self.counts[BOUNDS.partition_point(|b| *b < n).min(BOUNDS.len() - 1)] += 1;
        self.sum += u64::from(n);
    }
    fn merge(&mut self, other: &Self) {
        self.sum += other.sum;
        for (x, y) in self.counts.iter_mut().zip(other.counts) {
            *x += y
        }
    }
    fn n(&self) -> u64 {
        self.counts.iter().sum()
    }
    fn percentile(&self, p: u64) -> Option<u32> {
        let target = (self.n() * p).div_ceil(100);
        if target == 0 {
            return None;
        }
        let mut acc = 0;
        for (i, count) in self.counts.iter().enumerate() {
            acc += count;
            if acc >= target {
                return Some(BOUNDS[i]);
            }
        }
        None
    }
    fn summary(&self) -> Value {
        let n = self.n();
        json!({"n":n,"mean":self.sum as f64/n.max(1) as f64,"p75":self.percentile(75),"p95":self.percentile(95),"p99":self.percentile(99)})
    }
}

#[derive(Default, Clone)]
struct Minute {
    minute: i64,
    requests: Histogram,
    search: Histogram,
    errors: u64,
    limited: u64,
    denied: u64,
    vitals: [Histogram; 3],
    assets: u64,
}
#[derive(Default)]
pub(crate) struct Monitor(StdMutex<VecDeque<Minute>>);
impl Monitor {
    fn window(&self, now: i64) -> std::sync::MutexGuard<'_, VecDeque<Minute>> {
        let mut q = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if q.back().is_some_and(|b| b.minute > now) {
            q.clear()
        }
        while q.front().is_some_and(|b| b.minute <= now - WINDOW) {
            q.pop_front();
        }
        if q.back().is_none_or(|m| m.minute != now) {
            q.push_back(Minute {
                minute: now,
                ..Default::default()
            });
        }
        q
    }
    fn update(&self, f: impl FnOnce(&mut Minute)) {
        f(self.window(Utc::now().timestamp() / 60).back_mut().unwrap())
    }
    pub(crate) fn record(&self, path: &str, status: u16, ms: u32) {
        self.update(|m| {
            m.requests.add(ms);
            if path == "/api/v1/search" {
                m.search.add(ms)
            }
            m.errors += u64::from(status >= 500);
            m.limited += u64::from(status == 429);
            m.denied += u64::from(status == 403);
        });
    }
    pub(crate) fn reset(&self) {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).clear()
    }
    fn report(&self) -> Value {
        let now = Utc::now().timestamp() / 60;
        let q = self.window(now).clone();
        let mut all = Minute::default();
        let mut series = Vec::new();
        for t in (now - WINDOW + 1)..=now {
            let mut count = 0;
            let mut limited = 0;
            let mut errors = 0;
            if let Some(m) = q.iter().find(|m| m.minute == t) {
                count = m.requests.n();
                limited = m.limited;
                errors = m.errors;
                all.errors += errors;
                all.denied += m.denied;
                all.limited += limited;
                all.requests.merge(&m.requests);
                all.search.merge(&m.search);
                for (v, h) in all.vitals.iter_mut().zip(&m.vitals) {
                    v.merge(h)
                }
                all.assets += m.assets;
            }
            series.push(json!({"at":t*60,"count":count,"limited":limited,"errors":errors}));
        }
        let qps = q
            .iter()
            .find(|m| m.minute == now - 1)
            .map_or(0, |m| m.requests.n()) as f64
            / 60.;
        json!({"requests":all.requests.summary(),"qps":qps,"errors":all.errors,"limited":all.limited,"denied":all.denied,
            "series":series,"search":all.search.summary(),"assets":all.assets,
            "lcp":all.vitals[0].summary(),"cls":all.vitals[1].summary(),"inp":all.vitals[2].summary()})
    }
}
#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Metric {
    Lcp,
    Cls,
    Inp,
    Asset,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Reading {
    metric: Metric,
    value: u32,
}
async fn vitals(State(s): State<Shared>, Json(v): Json<Reading>) -> Result<StatusCode, ApiError> {
    if v.value > 120000 {
        return Err(bad("样本超出范围"));
    }
    s.monitor.update(|m| match v.metric {
        Metric::Lcp => m.vitals[0].add(v.value),
        Metric::Cls => m.vitals[1].add(v.value),
        Metric::Inp => m.vitals[2].add(v.value),
        Metric::Asset => m.assets += 1,
    });
    Ok(StatusCode::NO_CONTENT)
}

// Only inspect a small tail of the sanitized access log, never return log lines.
async fn proxy_timing() -> Option<Value> {
    let buf = tokio::task::spawn_blocking(|| {
        use std::io::{Read, Seek, SeekFrom};
        let (mut file, size) = logbook::open_log(&logbook::path(EDGE.access_log()))?;
        file.seek(SeekFrom::Start(size.saturating_sub(128 * 1024)))
            .ok()?;
        let mut buf = Vec::new();
        file.take(128 * 1024).read_to_end(&mut buf).ok()?;
        Some(buf)
    })
    .await
    .ok()??;
    let mut upstream = Histogram::default();
    let mut total = Histogram::default();
    for line in String::from_utf8_lossy(&buf).lines().rev().take(500) {
        if let Some((request, backend)) = EDGE.timing(line) {
            total.add(request);
            if let Some(duration) = backend {
                upstream.add(duration);
            }
        }
    }
    Some(json!({"upstream":upstream.summary(),"total":total.summary()}))
}
async fn diagnostics(s: &AppState) -> Result<Value, sqlx::Error> {
    let no_index: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM information_schema.tables t
         WHERE t.table_schema=DATABASE() AND t.table_type='BASE TABLE'
         AND NOT EXISTS (SELECT 1 FROM information_schema.statistics i
                         WHERE i.table_schema=t.table_schema AND i.table_name=t.table_name AND i.seq_in_index=1)"
    ).fetch_one(&s.db).await?;
    let certs = sqlx::query_as::<_, (Option<i64>, i64)>(
        "SELECT CAST(MIN(FLOOR(TIMESTAMPDIFF(SECOND, UTC_TIMESTAMP(),not_after)/86400)) AS SIGNED),
                COUNT(CASE WHEN status='failed' THEN 1 END)
         FROM ssl_certificates",
    )
    .fetch_one(&s.db)
    .await?;
    let banned: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM login_ip_windows WHERE expires_at>UTC_TIMESTAMP() AND blocked_at IS NOT NULL"
    ).fetch_one(&s.db).await?;
    Ok(
        json!({"unindexed":no_index,"cert_days":certs.0,"cert_failures":certs.1,"login_bans":banned}),
    )
}
async fn report(_: AuthUser, State(s): State<Shared>) -> ResultJson {
    let (timings, connections, diag) = tokio::join!(
        proxy_timing(),
        EDGE.connections(&s.http_client),
        tokio::time::timeout(Duration::from_secs(2), diagnostics(&s)),
    );
    let mut v = s.monitor.report();
    v["cache"] = s.startup.stats();
    v["gateway"] = json!({"driver":EDGE.name(),"active":connections,"timing":timings});
    v["database"] = diag.ok().and_then(Result::ok).unwrap_or(Value::Null);
    v["pool"] = json!({"size":s.db.size(),"idle":s.db.num_idle(),"max":s.db.options().get_max_connections()});
    v["bans"] = json!(s.traffic.protection.active_bans());
    v["sampled_at"] = json!(Utc::now());
    Ok(ok(v))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn quantiles_merge_and_expire() {
        let mut h = Histogram::default();
        assert_eq!(h.percentile(95), None);
        for _ in 0..95 {
            h.add(5)
        }
        for _ in 0..5 {
            h.add(200)
        }
        assert_eq!(h.percentile(95), Some(8));
        assert_eq!(h.percentile(99), Some(200));
        let m = Monitor::default();
        for t in 0..120 {
            m.window(t).back_mut().unwrap().requests.merge(&h)
        }
        assert_eq!(m.window(119).len(), 60);
        assert_eq!(m.window(180).len(), 1);
    }
}
