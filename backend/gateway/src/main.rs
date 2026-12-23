use std::sync::Arc;
use std::time::Duration;

use qingci_gateway::config::GatewayConfig;
use qingci_gateway::modules::spawn_background_tasks;
use qingci_gateway::modules::traffic::TrafficTracker;
use qingci_gateway::webssh::WebSshState;
use qingci_gateway::{build_router, AppState};
use sqlx::mysql::MySqlPoolOptions;
use tracing::info;

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "qingci_gateway=info".into()),
        )
        .init();

    let cfg = GatewayConfig::from_env();
    let bind_addr = cfg.bind_addr;
    let db = MySqlPoolOptions::new()
        .max_connections(16)
        .connect_lazy(&cfg.database_url)
        .expect("Invalid DATABASE_URL for SQLx MySQL pool");

    let webssh = Arc::new(WebSshState::new(
        &cfg.secret_key,
        cfg.cors_origins.clone(),
        cfg.webssh_max_sessions,
        cfg.webssh_idle_timeout_secs,
    ));

    let http_client = reqwest::Client::builder()
        .timeout(Duration::from_secs(15))
        .redirect(reqwest::redirect::Policy::limited(5))
        .build()
        .expect("Failed to initialize reqwest client");

    let state = Arc::new(AppState {
        config: cfg,
        db,
        webssh,
        http_client,
        traffic: Arc::new(TrafficTracker::new()),
    });

    spawn_background_tasks(state.clone());

    let app = build_router(state.clone());
    let listener = tokio::net::TcpListener::bind(bind_addr)
        .await
        .expect("Failed to bind qingci-gateway listener");
    info!(
        "qingci-gateway v{} listening on {} (env={}, max_ssh={}, sites_dir={}, drops_dir={})",
        env!("CARGO_PKG_VERSION"),
        bind_addr,
        state.config.app_env,
        state.config.webssh_max_sessions,
        state.config.sites_dir.display(),
        state.config.drops_dir.display(),
    );
    axum::serve(listener, app).await.expect("Server error");
}
