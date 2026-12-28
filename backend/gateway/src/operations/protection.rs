use super::*;
use crate::protection::Policy;
use std::net::IpAddr;

const KEY: &str = "request_protection_v1";
static POLICY_WRITE: Mutex<()> = Mutex::const_new(());

pub(super) fn router() -> Router<Shared> {
    Router::new()
        .route("/ops/request-protection", get(summary).put(save))
        .route("/ops/request-protection/release", post(release))
}

// Startup and database restore read the policy once. No SQL on the request path.
pub async fn load_protection(state: &AppState) {
    let _lock = POLICY_WRITE.lock().await;
    let loaded = kv(state, KEY).await.and_then(|value| {
        if value == json!({}) {
            Ok(Policy::default())
        } else {
            Policy::parse(value)
        }
    });
    match loaded {
        Ok(policy) => state.traffic.protection.apply(policy),
        Err(_) => tracing::warn!("无法加载访问防护配置，保留现有规则"),
    }
}

#[derive(Deserialize)]
struct Filter {
    #[serde(default)]
    ip: String,
}

async fn summary(
    _: AuthUser,
    State(state): State<Shared>,
    Query(filter): Query<Filter>,
) -> ResultJson {
    if filter.ip.len() > 45 {
        return Err(bad("IP 地址过长"));
    }
    Ok(ok(state
        .traffic
        .protection
        .summary(&filter.ip.trim().to_ascii_lowercase())))
}

async fn save(
    user: AuthUser,
    State(state): State<Shared>,
    client: Client,
    Json(body): Json<Value>,
) -> ResultJson {
    let policy = Policy::parse(body)?;
    let _lock = POLICY_WRITE.lock().await;
    let mut tx = state.db.begin().await?;
    set_kv(&mut tx, KEY, &json!(policy)).await?;
    tx.commit().await?;
    state.traffic.protection.apply(policy);
    audit(
        &state,
        "ops",
        "request_policy_update",
        &user.username,
        &client.ip,
        "",
        &json!(policy).to_string(),
    )
    .await;
    Ok(ok(policy))
}

#[derive(Deserialize)]
struct Release {
    ip: IpAddr,
}

async fn release(
    user: AuthUser,
    State(state): State<Shared>,
    client: Client,
    Json(body): Json<Release>,
) -> ResultJson {
    let ip = body.ip.to_canonical();
    if !state.traffic.protection.release(ip) {
        return Err(bad("该 IP 没有生效中的内容访问限制"));
    }
    audit(
        &state,
        "ops",
        "request_ip_release",
        &user.username,
        &client.ip,
        &ip.to_string(),
        "解除公开内容访问限制",
    )
    .await;
    Ok(ok(json!({"released":true})))
}
