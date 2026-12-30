//! Per-gateway admission control. Never use a raw path, query or user agent as a cache key.
use crate::response::ApiError;
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use regex::bytes::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::{LazyLock, Mutex};
use std::time::Instant;

const MAX_CLIENTS: usize = 16_384;
const MINUTE: u64 = 60_000;
const COLLECTORS: &[&str] = &[
    "GPTBot",
    "CCBot",
    "ClaudeBot",
    "Bytespider",
    "Amazonbot",
    "AhrefsBot",
    "SemrushBot",
    "MJ12bot",
    "DotBot",
    "Scrapy",
    "HTTrack",
];

static COLLECTOR: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(&format!(r"(?i-u)\b(?:{})\b", COLLECTORS.join("|"))).unwrap());

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub(crate) struct Policy {
    block_collectors: bool,
    content_per_minute: u64,
    content_burst: u64,
    search_per_minute: u64,
    api_per_second: u64,
    strike_limit: u64,
    cooldown_minutes: u64,
}

impl Default for Policy {
    fn default() -> Self {
        Self {
            block_collectors: true,
            content_per_minute: 180,
            content_burst: 30,
            search_per_minute: 30,
            api_per_second: 30,
            strike_limit: 12,
            cooldown_minutes: 5,
        }
    }
}

impl Policy {
    pub(crate) fn parse(value: Value) -> Result<Self, ApiError> {
        let policy: Self = serde_json::from_value(value)
            .map_err(|_| ApiError::param_invalid("请提交完整的访问防护规则"))?;
        if !(10..=6000).contains(&policy.content_per_minute)
            || !(5..=300).contains(&policy.content_burst)
            || !(5..=600).contains(&policy.search_per_minute)
            || !(10..=300).contains(&policy.api_per_second)
            || !(3..=200).contains(&policy.strike_limit)
            || !(1..=60).contains(&policy.cooldown_minutes)
        {
            return Err(ApiError::param_invalid("访问防护参数超出允许范围"));
        }
        Ok(policy)
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Group {
    Comment,
    Content,
    Search,
    Api,
    Bootstrap,
}

fn has_keyword(query: &str) -> bool {
    query.split('&').any(|pair| {
        pair.split_once('=').is_some_and(|(name, value)| {
            !value.is_empty()
                && percent_encoding::percent_decode_str(name).eq(b"keyword".iter().copied())
        })
    })
}

fn group(path: &str, query: Option<&str>) -> Option<Group> {
    let Some(route) = path.strip_prefix(crate::API_V1) else {
        return match path {
            "/social-card/{slug}"
            | "/social-card/_/meta"
            | "/social-card/_/resolve"
            | "/social-card/_/page"
            | "/feed.xml"
            | "/sitemap.xml" => Some(Group::Content),
            "/go/{code}" | "/uploads/{*path}" | "/s/{slug}" | "/s/{slug}/"
            | "/s/{slug}/{*rest}" => Some(Group::Api),
            _ => None, // Git 独立协议、robots.txt
        };
    };
    match route {
        "/health" | "/health/db" | "/gateway/health" | "/gateway/auth/verify" => None,
        r if r.starts_with("/exam/take/") => None,
        "/search" => Some(Group::Search),
        "/blog/comments" => Some(Group::Comment),
        "/analytics/vitals" | "/analytics/views" => Some(Group::Content),
        "/blog/posts" | "/share/shares" if query.is_some_and(has_keyword) => Some(Group::Search),
        "/home/bootstrap" | "/home/background/{name}" | "/home/config" | "/platform/modules" => {
            Some(Group::Bootstrap)
        }
        "/platform/portal" | "/home/about" => Some(Group::Content),
        r if r.starts_with("/blog/") && !r.starts_with("/blog/admin/") => Some(Group::Content),
        r if r.starts_with("/share/shares") => Some(Group::Content),
        _ => Some(Group::Api),
    }
}

// One request costs 60,000 units. Decay over monotonic milliseconds keeps fractional
// credit even under a continuous stream of rejected requests.
#[derive(Default)]
struct Bucket {
    debt: u64,
    last: u64,
}
impl Bucket {
    fn wait(&mut self, now: u64, rate: u64, capacity: u64) -> u64 {
        self.debt = self
            .debt
            .saturating_sub(now.saturating_sub(self.last).saturating_mul(rate));
        self.last = now;
        let cost = self.debt + MINUTE;
        if cost > capacity * MINUTE {
            return (cost - capacity * MINUTE).div_ceil(rate);
        }
        self.debt = cost;
        0
    }
}

#[derive(Default)]
struct Client {
    last: u64,
    content: Bucket,
    search: Bucket,
    comment: Bucket,
    api: Bucket,
    bootstrap: Bucket,
    strikes: u64,
    window: u64,
    until: u64,
    reason: &'static str,
}

impl Client {
    fn admit(&mut self, group: Group, now: u64, policy: Policy) -> u64 {
        self.last = now;
        match group {
            Group::Bootstrap => return self.bootstrap.wait(now, 7200, 480),
            Group::Api => {
                return self
                    .api
                    .wait(now, policy.api_per_second * 60, policy.api_per_second * 3)
            }
            _ => {}
        }
        if self.until > now {
            return self.until - now;
        }
        // Search has its own tighter budget, but successful queries also consume content quota.
        if group == Group::Comment {
            let wait = self.comment.wait(now, 3, 3);
            if wait > 0 {
                return wait;
            }
        }
        let search_wait = if group == Group::Search {
            self.search.wait(now, policy.search_per_minute, 6)
        } else {
            0
        };
        let wait = if search_wait > 0 {
            search_wait
        } else {
            self.content
                .wait(now, policy.content_per_minute, policy.content_burst)
        };
        if wait == 0 {
            return 0;
        }
        if self.strikes == 0 || now - self.window >= MINUTE {
            self.window = now;
            self.strikes = 0;
        }
        self.strikes += 1;
        if self.strikes < policy.strike_limit {
            return wait;
        }
        self.reason = if search_wait > 0 {
            "搜索请求持续超限"
        } else {
            "公开内容请求持续超限"
        };
        self.strikes = 0;
        self.until = now + policy.cooldown_minutes * MINUTE;
        self.until - now
    }
}

#[derive(Default)]
struct State {
    policy: Policy,
    clients: HashMap<IpAddr, Client>,
    overflow: Client,
    last_gc: u64,
    denied: u64,
    throttled: u64,
}

impl State {
    fn admit(&mut self, group: Group, ip: IpAddr, now: u64) -> u64 {
        if now - self.last_gc >= MINUTE {
            self.last_gc = now;
            self.clients
                .retain(|_, c| c.until > now || now - c.last < 2 * MINUTE);
        }
        // At capacity, unseen addresses share a limited fallback rather than allocating
        // indefinitely or evicting existing bans. Never ban the shared bucket.
        let wait = if self.clients.len() >= MAX_CLIENTS && !self.clients.contains_key(&ip) {
            self.overflow.strikes = 0;
            self.overflow.admit(group, now, self.policy)
        } else {
            self.clients
                .entry(ip)
                .or_default()
                .admit(group, now, self.policy)
        };
        if wait > 0 {
            self.throttled += 1;
        }
        wait
    }
}

pub(crate) struct Protection {
    start: Instant,
    state: Mutex<State>,
}

impl Default for Protection {
    fn default() -> Self {
        Self {
            start: Instant::now(),
            state: Mutex::default(),
        }
    }
}

impl Protection {
    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn now(&self) -> u64 {
        self.start.elapsed().as_millis() as u64
    }

    pub(crate) fn apply(&self, policy: Policy) {
        let mut state = self.lock();
        if state.policy != policy {
            state.policy = policy;
            let now = self.now();
            state.clients.retain(|_, c| {
                if c.until <= now {
                    return false;
                }
                // Do not carry debt measured under a different rate or capacity.
                *c = Client {
                    until: c.until,
                    reason: c.reason,
                    last: now,
                    ..Client::default()
                };
                true
            });
            state.overflow = Client::default();
        }
    }

    pub(crate) fn release(&self, ip: IpAddr) -> bool {
        let mut state = self.lock();
        let now = self.now();
        if let Some(c) = state.clients.get_mut(&ip).filter(|c| c.until > now) {
            c.until = 0;
            c.content = Bucket::default();
            c.search = Bucket::default();
            return true;
        }
        false
    }

    pub(crate) fn active_bans(&self) -> usize {
        let state = self.lock();
        let now = self.now();
        state
            .clients
            .values()
            .filter(|client| client.until > now)
            .count()
    }

    pub(crate) fn summary(&self, filter: &str) -> Value {
        let (policy, denied, throttled, mut bans) = {
            let state = self.lock();
            let now = self.now();
            let bans: Vec<_> = state
                .clients
                .iter()
                .filter(|(_, c)| c.until > now)
                .map(|(ip, c)| (*ip, (c.until - now).div_ceil(1000), c.reason))
                .collect();
            (state.policy, state.denied, state.throttled, bans)
        };
        let count = bans.len();
        bans.sort_unstable_by_key(|(ip, remaining, _)| (std::cmp::Reverse(*remaining), *ip));
        let rows: Vec<_> = bans
            .into_iter()
            .filter(|(ip, _, _)| ip.to_string().contains(filter))
            .take(100)
            .map(|(ip, remaining, reason)| json!({"ip":ip,"remaining":remaining,"reason":reason}))
            .collect();
        json!({"rules":policy,"defaults":Policy::default(),"collectors":COLLECTORS,
               "denied":denied,"throttled":throttled,"bans":rows,"total":count})
    }

    pub(crate) fn robots(&self) -> String {
        if !self.lock().policy.block_collectors {
            return String::new();
        }
        let mut rules = String::new();
        for name in COLLECTORS {
            rules.push_str(&format!("User-agent: {name}\n"));
        }
        rules.push_str("Disallow: /\n\n");
        rules
    }

    pub(crate) fn check(
        &self,
        path: &str,
        query: Option<&str>,
        headers: &HeaderMap,
        ip: IpAddr,
    ) -> Option<Response> {
        let group = group(path, query)?;
        let collector = matches!(group, Group::Content | Group::Search | Group::Comment)
            && headers
                .get(header::USER_AGENT)
                .is_some_and(|agent| COLLECTOR.is_match(agent.as_bytes()));
        let wait = {
            let mut state = self.lock();
            if collector && state.policy.block_collectors {
                state.denied += 1;
                drop(state);
                return Some(reject(ApiError::forbidden("该资源不允许自动采集"), None));
            }
            state.admit(group, ip, self.now())
        };
        if wait == 0 {
            return None;
        }
        let seconds = wait.div_ceil(1000);
        Some(reject(
            ApiError::new(
                StatusCode::TOO_MANY_REQUESTS,
                10004,
                format!("请求过于频繁，请在 {seconds} 秒后重试"),
            ),
            Some(seconds),
        ))
    }
}

fn reject(error: ApiError, retry: Option<u64>) -> Response {
    let mut response = error.into_response();
    let headers = response.headers_mut();
    headers.insert(
        header::CACHE_CONTROL,
        axum::http::HeaderValue::from_static("private, no-store"),
    );
    if let Some(seconds) = retry {
        headers.insert(header::RETRY_AFTER, seconds.into());
    }
    response
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn comment_quota_is_separate_from_reading() {
        let mut c = Client::default();
        let policy = Policy::default();
        let group = group("/api/v1/blog/comments", None).unwrap();
        assert_eq!(group, Group::Comment);
        for _ in 0..3 {
            assert_eq!(c.admit(group, 0, policy), 0);
        }
        assert_eq!(c.admit(group, 0, policy), 20_000);
        assert_eq!(c.admit(Group::Content, 1, policy), 0);
        assert_eq!(c.admit(group, 20_000, policy), 0);
    }

    #[test]
    fn refill_and_cooldown_do_not_extend_on_retry() {
        let mut c = Client::default();
        let policy = Policy {
            content_per_minute: 60,
            content_burst: 5,
            strike_limit: 3,
            cooldown_minutes: 1,
            ..Policy::default()
        };
        for _ in 0..5 {
            assert_eq!(c.admit(Group::Content, 0, policy), 0);
        }
        assert_eq!(c.admit(Group::Content, 0, policy), 1000);
        assert_eq!(c.admit(Group::Content, 500, policy), 500);
        assert_eq!(c.admit(Group::Content, 1000, policy), 0);
        assert_eq!(c.admit(Group::Content, 1000, policy), MINUTE);
        assert_eq!(c.admit(Group::Search, 2000, policy), 59000);
        assert_eq!(c.admit(Group::Api, 2000, policy), 0);
        assert_eq!(c.admit(Group::Content, 61000, policy), 0);
    }

    #[test]
    fn high_volume_is_bounded_and_inactive_addresses_expire() {
        let mut state = State::default();
        for i in 0..MAX_CLIENTS as u32 + 100 {
            state.admit(Group::Api, std::net::Ipv4Addr::from(i).into(), 0);
        }
        assert_eq!(state.clients.len(), MAX_CLIENTS);
        assert!(state.throttled > 0);
        assert_eq!(state.overflow.until, 0);
        state.admit(Group::Api, "192.0.2.1".parse().unwrap(), 2 * MINUTE);
        assert_eq!(state.clients.len(), 1);
    }

    #[test]
    fn public_keyword_filters_share_the_search_budget() {
        for path in ["/api/v1/blog/posts", "/api/v1/share/shares"] {
            assert_eq!(
                group(path, Some("page=2&%6Beyword=abc")),
                Some(Group::Search)
            );
            assert_eq!(
                group(path, Some("tag=keyword&keyword=")),
                Some(Group::Content)
            );
        }
    }

    #[test]
    fn search_and_content_limits_are_per_address_and_ignore_cookie() {
        let guard = Protection::default();
        let ip = "192.0.2.1".parse().unwrap();
        let mut h = HeaderMap::new();
        for _ in 0..6 {
            assert!(guard.check("/api/v1/search", None, &h, ip).is_none());
        }
        h.insert(
            header::COOKIE,
            "qingci_session=not-verified".parse().unwrap(),
        );
        let response = guard.check("/api/v1/search", None, &h, ip).unwrap();
        assert_eq!(response.status(), 429);
        assert_eq!(response.headers()[header::RETRY_AFTER], "2");
        assert_eq!(
            response.headers()[header::CACHE_CONTROL],
            "private, no-store"
        );
        assert!(guard
            .check("/api/v1/search", None, &h, "2001:db8::1".parse().unwrap())
            .is_none());
        assert!(guard.check("/api/v1/blog/posts", None, &h, ip).is_none());
    }

    #[test]
    fn collectors_have_no_effect_on_login_exams_or_git() {
        let guard = Protection::default();
        let ip = "192.0.2.1".parse().unwrap();
        let mut h = HeaderMap::new();
        h.insert(
            header::USER_AGENT,
            "Mozilla/5.0 (compatible; gptBOT/1.2)".parse().unwrap(),
        );
        for path in ["/social-card/_/meta", "/social-card/{slug}", "/feed.xml"] {
            assert_eq!(group(path, None), Some(Group::Content));
            assert_eq!(guard.check(path, None, &h, ip).unwrap().status(), 403);
        }
        for route in [
            "/robots.txt",
            "/healthz",
            "/{repo}/git-receive-pack",
            "/actions/{bundle}",
            "/api/v1/health/db",
            "/api/v1/exam/take/{token}/save",
        ] {
            assert_eq!(group(route, None), None);
        }
        assert!(guard
            .check("/api/v1/auth/passkey/login/begin", None, &h, ip)
            .is_none());
        h.insert(header::USER_AGENT, "Googlebot/2.1".parse().unwrap());
        assert!(guard.check("/feed.xml", None, &h, ip).is_none());
        guard.apply(Policy {
            block_collectors: false,
            ..Policy::default()
        });
        h.insert(header::USER_AGENT, "GPTBot".parse().unwrap());
        assert!(guard.check("/feed.xml", None, &h, ip).is_none());
        assert!(guard.robots().is_empty());
    }
}
