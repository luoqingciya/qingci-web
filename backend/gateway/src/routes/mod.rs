pub mod account;
pub(crate) mod analytics;
pub mod blog;
mod comments;
pub mod dashboard;
mod editor;
pub use editor::release_scheduled;
pub mod health;
pub mod home;
pub(crate) mod links;
pub mod revisions;
pub mod search;
pub mod seo;
pub mod share;
pub(crate) mod startup;
pub mod workspace;

use std::sync::Arc;

use axum::routing::{get, patch, post};
use axum::Router;

use crate::AppState;

pub fn router() -> Router<Arc<AppState>> {
    Router::new()
        .merge(analytics::router())
        .merge(links::router())
        .merge(comments::router())
        .merge(editor::router())
        // Health checks
        .route("/gateway/health", get(health::gateway_health))
        .route("/health", get(health::api_health))
        .route("/health/db", get(health::api_health_db))
        .route("/auth/setup/status", get(account::setup_status))
        .route("/auth/me", get(account::me))
        .route("/auth/logout", post(account::logout))
        .route("/search", get(search::search))
        .route("/search/status", get(search::index_status))
        .route("/ws/dashboard", get(dashboard::dashboard))
        .merge(workspace::router())
        .route("/home/bootstrap", get(startup::bootstrap))
        .route("/home/background/{name}", get(startup::background))
        // Home
        .route(
            "/home/config",
            get(home::get_config).put(home::update_config),
        )
        .route("/home/about", get(home::get_about))
        // Blog (public read) — /archive/all MUST precede /archive/{year}
        .route("/blog/posts", get(blog::list_posts))
        .route("/blog/posts/{slug}", get(blog::get_post))
        .route("/blog/categories", get(blog::list_categories))
        .route("/blog/tags", get(blog::list_tags))
        .route("/blog/archive", get(blog::list_archive))
        .route("/blog/archive/all", get(blog::list_archive_grouped))
        .route("/blog/archive/{year}", get(blog::list_archive_year))
        .route(
            "/blog/admin/posts/{post_id}/revisions",
            get(revisions::list_revisions),
        )
        .route(
            "/blog/admin/posts/{post_id}/revisions/{revision_id}",
            get(revisions::get_revision),
        )
        // Share
        .route("/share/admin/shares", post(share::create_share))
        .route(
            "/share/admin/shares/{share_id}",
            patch(share::update_share).delete(share::delete_share),
        )
        .route("/share/shares", get(share::list_shares))
        .route("/share/shares/{share_id}", get(share::get_share))
}

pub(crate) fn public_router() -> Router<Arc<AppState>> {
    Router::new()
        .route("/sitemap.xml", get(seo::sitemap))
        .route("/robots.txt", get(seo::robots))
        .route("/feed.xml", get(seo::feed))
        .route("/social-card/_/resolve", get(seo::resolve_alias))
        .route("/social-card/_/page", get(seo::public_page))
        .route("/social-card/_/meta", get(seo::social_meta))
        .route("/social-card/{slug}", get(seo::social_card))
}
