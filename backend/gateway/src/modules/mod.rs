pub mod cron;
pub mod fileshare;
pub mod gateway_rules;
pub mod pastes;
pub mod portal;
pub mod shortlinks;
pub mod sites;
pub mod traffic;
mod upload;

use std::sync::Arc;
use std::time::Duration;

use axum::routing::get;
use axum::Router;

use crate::auth;
use crate::AppState;

pub fn router() -> Router<Arc<AppState>> {
    Router::new()
        .route("/gateway/auth/verify", get(auth::verify_auth_request))
        .merge(sites::router())
        .merge(gateway_rules::router())
        .merge(portal::router())
        .merge(shortlinks::router())
        .merge(pastes::router())
        .merge(fileshare::router())
        .merge(cron::router())
        .merge(traffic::router())
}

pub fn spawn_background_tasks(state: Arc<AppState>) {
    // 1. 服务健康探针（启动 10s 后首跑，每 60s 巡检一次）
    let probe_state = state.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_secs(10)).await;
        loop {
            let _ = gateway_rules::run_health_probes(&probe_state).await;
            tokio::time::sleep(Duration::from_secs(60)).await;
        }
    });

    // 2. HTTP 定时任务调度器（每 15s 巡检一次到期作业）
    let cron_state = state.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_secs(15)).await;
        loop {
            cron::run_due_jobs(&cron_state).await;
            tokio::time::sleep(Duration::from_secs(15)).await;
        }
    });

    // 3. 预约文章到期后同步动态及搜索索引，重启后也补发。
    let publishing = state.clone();
    tokio::spawn(async move {
        loop {
            if let Err(error) = crate::routes::release_scheduled(&publishing).await {
                tracing::warn!(?error, "预约文章同步失败");
            }
            tokio::time::sleep(Duration::from_secs(5)).await;
        }
    });

    // 4. 过期剪贴板 / 文件中转清理（每 15 分钟）
    let clean_state = state;
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_secs(30)).await;
        loop {
            crate::routes::analytics::cleanup(&clean_state).await;
            pastes::cleanup_expired(&clean_state).await;
            fileshare::cleanup_expired(&clean_state).await;
            tokio::time::sleep(Duration::from_secs(900)).await;
        }
    });
}
