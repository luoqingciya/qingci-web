pub mod cron;
pub mod fileshare;
pub mod gateway_rules;
pub mod pastes;
pub mod portal;
pub mod shortlinks;
pub mod sites;
pub mod traffic;
pub(crate) mod upload;

use std::sync::Arc;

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
