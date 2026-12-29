mod cli;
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
        .with_writer(std::io::stderr)
        .with_ansi(false)
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "qingci_gateway=info".into()),
        )
        .init();

    let args: Vec<_> = std::env::args().skip(1).collect();
    if args
        .first()
        .is_some_and(|a| matches!(a.as_str(), "--help" | "-h" | "help"))
    {
        println!("qingci-gateway [serve | check-db | dump | migrate | status | unlock | reset-password [--password-stdin] | purge-sessions | purge-orphans [--delete] | purge-snapshots [--days N] | maintain [--apply] | notify-todo-due | rebuild-search [--if-missing] | bootstrap-tls 1|2]");
        return;
    }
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

    if args.first().is_some_and(|c| c != "serve") {
        if let Err(e) = cli::run(&state, &args).await {
            eprintln!("{e:?}");
            std::process::exit(1)
        }
        return;
    }
    for path in [
        &state.config.upload_dir,
        &state.config.sites_dir,
        &state.config.drops_dir,
        &state.config.cert_dir,
    ] {
        std::fs::create_dir_all(path).expect("无法创建数据目录");
    }
    qingci_gateway::operations::load_protection(&state).await;
    qingci_gateway::operations::start(state.clone());
    qingci_gateway::workspace_extra::start(state.clone());
    qingci_gateway::backup::start(state.clone());
    qingci_gateway::git_backup::start(state.clone());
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
    axum::serve(
        listener,
        app.into_make_service_with_connect_info::<std::net::SocketAddr>(),
    )
    .await
    .expect("Server error");
}
