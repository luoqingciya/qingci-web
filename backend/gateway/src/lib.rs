mod ai_gateway;
pub mod auth;
pub mod background;
pub mod backup;
pub mod config;
pub mod crypto;
pub(crate) mod edge;
pub mod exams;
pub mod files;
pub mod git_backup;
pub mod identity;
pub mod indexer;
pub mod modules;
pub mod operations;
mod protection;
pub mod response;
pub mod routes;
pub mod schema;
pub mod secrets;
pub mod sftp;
pub mod shell;
pub mod webssh;
pub mod workspace_extra;

use std::{sync::Arc, time::Duration};

use axum::http::{header, HeaderValue, Method};
use axum::middleware;
use axum::response::Response;
use axum::routing::get;
use axum::Router;
use sqlx::MySqlPool;
use tower_http::cors::CorsLayer;

use crate::config::GatewayConfig;
use crate::modules::traffic::{traffic_middleware, TrafficTracker};
use crate::webssh::WebSshState;

/// All website API routes, including WebSockets, are relative to this mount.
pub const API_V1: &str = "/api/v1";

pub struct AppState {
    pub config: GatewayConfig,
    pub db: MySqlPool,
    pub webssh: Arc<WebSshState>,
    pub http_client: reqwest::Client,
    pub traffic: Arc<TrafficTracker>,
    pub(crate) startup: routes::startup::Cache,
    pub(crate) monitor: operations::performance::Monitor,
    pub cards: routes::seo::CardCache,
    pub(crate) ai: ai_gateway::Runtime,
}

impl AppState {
    /// Construct the shared services used by HTTP handlers and background tasks.
    /// The caller owns pool sizing and may supply a single-connection test pool.
    pub fn new(config: GatewayConfig, db: MySqlPool) -> Self {
        let webssh = Arc::new(WebSshState::new(
            &config.secret_key,
            config.cors_origins.clone(),
            config.webssh_max_sessions,
            config.webssh_idle_timeout_secs,
        ));
        let http_client = reqwest::Client::builder()
            .timeout(Duration::from_secs(15))
            .redirect(reqwest::redirect::Policy::limited(5))
            .build()
            .expect("Failed to initialize reqwest client");
        Self {
            config,
            db,
            webssh,
            http_client,
            traffic: Arc::new(TrafficTracker::new()),
            startup: Default::default(),
            monitor: Default::default(),
            cards: Default::default(),
            ai: Default::default(),
        }
    }
}

// API responses may contain session-specific data even when no cookie is renewed.
// Preserve intentional route-level policies and leave public files outside this layer.
async fn default_api_cache_policy(mut response: Response) -> Response {
    response
        .headers_mut()
        .entry(header::CACHE_CONTROL)
        .or_insert(HeaderValue::from_static("private, no-store"));
    response
}

pub fn build_router(state: Arc<AppState>) -> Router {
    let api = Router::new()
        .merge(routes::router())
        .merge(identity::router())
        .nest("/ai", ai_gateway::router())
        .merge(workspace_extra::router())
        .merge(files::router())
        .merge(shell::router())
        .merge(backup::router())
        .merge(git_backup::router())
        .merge(operations::router())
        .merge(exams::router())
        .route("/search/rebuild", axum::routing::post(indexer::rebuild))
        .merge(modules::router())
        .route("/shell/ws", get(webssh::ws_handler))
        .layer(middleware::map_response(default_api_cache_policy));

    // Public links and Git's wire protocol have their own stable URL schemes.
    let mut app = Router::new()
        .nest(API_V1, api)
        .merge(routes::public_router())
        .merge(files::public_router())
        .merge(modules::sites::public_router())
        .merge(modules::shortlinks::public_router())
        .merge(git_backup::push_router())
        .layer(middleware::from_fn_with_state(state.clone(), auth::guard))
        .layer(middleware::from_fn_with_state(
            state.clone(),
            traffic_middleware,
        ));

    if !state.config.cors_origins.is_empty() {
        let origins: Vec<HeaderValue> = state
            .config
            .cors_origins
            .iter()
            .filter_map(|o| HeaderValue::from_str(o).ok())
            .collect();
        if !origins.is_empty() {
            let cors = CorsLayer::new()
                .allow_origin(origins)
                .allow_credentials(true)
                .allow_methods([
                    Method::GET,
                    Method::POST,
                    Method::PUT,
                    Method::PATCH,
                    Method::DELETE,
                    Method::OPTIONS,
                ])
                .allow_headers([header::CONTENT_TYPE, header::ACCEPT]);
            app = app.layer(cors);
        }
    }

    app.layer(middleware::from_fn_with_state(
        state.clone(),
        git_backup::isolate_host,
    ))
    .with_state(state)
}
