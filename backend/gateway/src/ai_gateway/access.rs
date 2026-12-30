use super::*;
use axum::{extract::FromRequestParts, http::request::Parts};
use std::{
    collections::{HashMap, VecDeque},
    sync::Mutex,
};

#[derive(Clone, Serialize)]
struct Temporary {
    id: String,
    ip: String,
    expires_at: i64,
    #[serde(skip)]
    user: i64,
    #[serde(skip)]
    session: String,
}

#[derive(Default)]
pub(super) struct Registry {
    temporary: Mutex<HashMap<String, Temporary>>,
    windows: Mutex<HashMap<String, VecDeque<Instant>>>,
}
impl Registry {
    fn tokens(&self) -> std::sync::MutexGuard<'_, HashMap<String, Temporary>> {
        let mut lock = self.temporary.lock().unwrap();
        let now = chrono::Utc::now().timestamp();
        lock.retain(|_, k| k.expires_at > now);
        lock
    }
    pub(super) fn list(&self) -> Value {
        json!(self.tokens().values().collect::<Vec<_>>())
    }
    pub(super) fn revoke(&self, id: &str) {
        self.tokens().retain(|_, k| id != "all" && k.id != id)
    }
    fn allow(&self, id: &str, rpm: i32) -> bool {
        if rpm == 0 {
            return true;
        }
        let mut windows = self.windows.lock().unwrap();
        let minute = Duration::from_secs(60);
        if windows.len() >= 128 {
            windows.retain(|_, q| q.back().is_some_and(|at| at.elapsed() < minute));
        }
        let q = windows.entry(id.to_owned()).or_default();
        while q.front().is_some_and(|at| at.elapsed() >= minute) {
            q.pop_front();
        }
        if q.len() >= rpm as usize {
            return false;
        }
        q.push_back(Instant::now());
        true
    }
}
pub(super) async fn issue(user: AuthUser, client: Client, State(s): App) -> Result {
    let token = format!("gwt-{}", random_code(48));
    let temp = Temporary {
        id: random_code(18),
        ip: client.ip.clone(),
        session: client.current_hash()?.to_owned(),
        user: user.id,
        expires_at: chrono::Utc::now().timestamp() + 86400,
    };
    let data = json!({"key":token,"session":temp});
    {
        let mut keys = s.ai.access.tokens();
        if keys.len() >= 100 {
            return Err(invalid("临时密钥数量已达上限，请撤销不用的密钥"));
        }
        keys.insert(auth::sha256_hex(&token), temp);
    }
    operations::audit(
        &s,
        "ai",
        "issue",
        &user.username,
        &client.ip,
        "临时密钥",
        "",
    )
    .await;
    Ok(ok(data))
}
pub(super) async fn revoke(
    user: AuthUser,
    client: Client,
    State(s): App,
    Path(id): Path<String>,
) -> Result {
    s.ai.access.revoke(&id);
    operations::audit(
        &s,
        "ai",
        "revoke",
        &user.username,
        &client.ip,
        "临时密钥",
        "",
    )
    .await;
    Ok(ok(json!(true)))
}
fn token(headers: &HeaderMap) -> &str {
    headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.split_once(' '))
        .filter(|(k, _)| k.eq_ignore_ascii_case("Bearer"))
        .map(|(_, v)| v)
        .or_else(|| headers.get("x-api-key")?.to_str().ok())
        .unwrap_or_default()
        .trim()
}
pub(super) async fn logout(State(s): App, headers: HeaderMap) -> Json<Value> {
    s.ai.access
        .tokens()
        .remove(&auth::sha256_hex(token(&headers)));
    ok(json!(true))
}

pub(super) struct Principal {
    pub label: String,
    pub ip: String,
    id: String,
    rpm: i32,
    routes: Vec<i64>,
}
impl Principal {
    pub fn permits(&self, id: i64) -> bool {
        self.routes.is_empty() || self.routes.contains(&id)
    }
    pub fn internal(label: &str) -> Self {
        Self {
            label: label.into(),
            ip: String::new(),
            id: String::new(),
            rpm: 0,
            routes: vec![],
        }
    }
}
fn denied() -> Failure {
    Failure(
        StatusCode::UNAUTHORIZED,
        "invalid_api_key",
        "密钥无效、已停用或已过期",
    )
}
impl FromRequestParts<Shared> for Principal {
    type Rejection = Failure;
    async fn from_request_parts(parts: &mut Parts, s: &Shared) -> Inference<Self> {
        let ip = crate::identity::client_ip(&parts.extensions, &parts.headers).to_string();
        let raw = token(&parts.headers);
        let digest = auth::sha256_hex(raw);
        if raw.starts_with("gwt-") {
            let k =
                s.ai.access
                    .tokens()
                    .get(&digest)
                    .filter(|k| k.ip == ip)
                    .cloned()
                    .ok_or_else(denied)?;
            if !auth::session_active(s, k.user, &k.session).await {
                s.ai.access.tokens().remove(&digest);
                return Err(denied());
            }
            return Ok(Self {
                label: format!("临时 · {}", &k.id[..6]),
                ip,
                id: k.id,
                rpm: 60,
                routes: vec![],
            });
        }
        if !raw.starts_with("gw-") || raw.len() != 51 {
            return Err(denied());
        }
        let key = sqlx::query_as::<_, Key>("SELECT * FROM ai_keys WHERE digest=? AND enabled=1")
            .bind(digest)
            .fetch_optional(&s.db)
            .await?
            .ok_or_else(denied)?;
        Ok(Self {
            label: format!("{} · {}", key.name, key.prefix),
            ip,
            id: key.id.to_string(),
            rpm: key.rate_limit_rpm,
            routes: key.route_ids.0,
        })
    }
}
pub(super) struct Grant(pub Principal, pub tokio::sync::OwnedSemaphorePermit);
impl FromRequestParts<Shared> for Grant {
    type Rejection = Failure;
    async fn from_request_parts(parts: &mut Parts, s: &Shared) -> Inference<Self> {
        let key = Principal::from_request_parts(parts, s).await?;
        if !s.ai.access.allow(&key.id, key.rpm) {
            relay::Log::new(&key, "", "", false).save(s, 429).await;
            return Err(Failure(
                StatusCode::TOO_MANY_REQUESTS,
                "rate_limit_exceeded",
                "超过每分钟调用限额，请稍后重试",
            ));
        }
        let slot = slot(s)?;
        if let Ok(id) = key.id.parse::<i64>() {
            sqlx::query("UPDATE ai_keys SET last_used_at=UTC_TIMESTAMP() WHERE id=? AND (last_used_at IS NULL OR last_used_at<UTC_TIMESTAMP()-INTERVAL 30 SECOND)")
              .bind(id).execute(&s.db).await?;
        }
        Ok(Self(key, slot))
    }
}
pub(super) fn slot(s: &AppState) -> Inference<tokio::sync::OwnedSemaphorePermit> {
    s.ai.slots.clone().try_acquire_owned().map_err(|_| {
        Failure(
            StatusCode::SERVICE_UNAVAILABLE,
            "server_busy",
            "并发请求过多，请稍后重试",
        )
    })
}
pub(super) async fn models(State(s): App, key: Principal) -> Inference<Json<Value>> {
    let rows:Vec<(i64,String,bool)>=sqlx::query_as("SELECT r.id,r.alias,r.is_default FROM ai_routes r JOIN ai_providers p ON p.id=r.provider_id WHERE r.enabled AND p.enabled ORDER BY r.is_default DESC,r.id").fetch_all(&s.db).await?;
    let data=rows.into_iter().filter(|r| key.permits(r.0)).map(|(_,alias,d)|json!({"id":alias,"object":"model","created":0,"owned_by":"qingci","is_default":d})).collect::<Vec<_>>();
    Ok(Json(json!({"object":"list","data":data})))
}
