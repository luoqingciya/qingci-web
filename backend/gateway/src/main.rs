mod cli;
use std::sync::Arc;
use std::time::Duration;

use qingci_gateway::config::GatewayConfig;
use qingci_gateway::{build_router, AppState};
use sqlx::mysql::MySqlPoolOptions;
use tokio::sync::watch;
use tracing::{info, warn};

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
        .max_connections(match std::env::var("QINGCI_PROFILE").as_deref() {
            Ok("small") => 8,
            Ok("performance") => 24,
            _ => 16,
        })
        .connect_lazy(&cfg.database_url)
        .expect("Invalid DATABASE_URL for SQLx MySQL pool");

    let state = Arc::new(AppState::new(cfg, db));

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
    let (shutdown, mut stop) = watch::channel(());
    let workers = qingci_gateway::background::run(state, stop.clone());
    let server = axum::serve(
        listener,
        app.into_make_service_with_connect_info::<std::net::SocketAddr>(),
    )
    .with_graceful_shutdown(async move {
        let _ = stop.changed().await;
    });
    let service = async { server.await.expect("Server error") };
    tokio::pin!(service, workers);
    tokio::select! {
        () = &mut service => return,
        () = &mut workers => panic!("后台调度器意外停止"),
        () = shutdown_signal() => { shutdown.send_replace(()); }
    }
    let drain = async {
        tokio::join!(service, workers);
        qingci_gateway::background::drain_writes().await;
    };
    // Leave time for the container entrypoint to stop MySQL and Meilisearch.
    if tokio::time::timeout(Duration::from_secs(10), drain)
        .await
        .is_err()
    {
        warn!("等待在途请求和后台任务结束超时");
    }
}

async fn shutdown_signal() {
    use tokio::signal::unix::{signal, SignalKind};
    let mut terminate = signal(SignalKind::terminate()).expect("SIGTERM");
    tokio::select! {
        _ = terminate.recv() => {},
        _ = tokio::signal::ctrl_c() => {},
    }
    info!("网关停止接收新请求和定时任务");
}
