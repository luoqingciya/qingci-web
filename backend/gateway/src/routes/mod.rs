pub mod account;
pub mod blog;
pub mod dashboard;
mod editor;
pub use editor::release_scheduled;
pub mod health;
pub mod home;
pub mod revisions;
pub mod search;
pub mod seo;
pub mod share;
pub mod workspace;

use std::sync::Arc;

use axum::routing::{get, patch, post};
use axum::Router;

use crate::AppState;

pub fn router() -> Router<Arc<AppState>> {
    Router::new()
        .merge(editor::router())
        // Health checks
        .route("/health", get(health::gateway_health))
        .route("/api/health", get(health::api_health))
        .route("/api/health/db", get(health::api_health_db))
        .route("/api/auth/setup/status", get(account::setup_status))
        .route("/api/auth/me", get(account::me))
        .route("/api/auth/logout", post(account::logout))
        .route("/api/search", get(search::search))
        .route("/api/search/status", get(search::index_status))
        .route("/api/ws/dashboard", get(dashboard::dashboard))
        .merge(workspace::router())
        // Home
        .route(
            "/api/home/config",
            get(home::get_config).put(home::update_config),
        )
        .route("/api/home/about", get(home::get_about))
        // Blog (public read) — /archive/all MUST precede /archive/{year}
        .route("/api/blog/posts", get(blog::list_posts))
        .route("/api/blog/posts/{slug}", get(blog::get_post))
        .route("/api/blog/categories", get(blog::list_categories))
        .route("/api/blog/tags", get(blog::list_tags))
        .route("/api/blog/archive", get(blog::list_archive))
        .route("/api/blog/archive/all", get(blog::list_archive_grouped))
        .route("/api/blog/archive/{year}", get(blog::list_archive_year))
        .route(
            "/api/blog/admin/posts/{post_id}/revisions",
            get(revisions::list_revisions),
        )
        .route(
            "/api/blog/admin/posts/{post_id}/revisions/{revision_id}",
            get(revisions::get_revision),
        )
        // SEO & RSS (root paths)
        .route("/sitemap.xml", get(seo::sitemap))
        .route("/robots.txt", get(seo::robots))
        .route("/feed.xml", get(seo::feed))
        .route("/social-card/{slug}", get(seo::social_card))
        // Share
        .route("/api/share/admin/shares", post(share::create_share))
        .route(
            "/api/share/admin/shares/{share_id}",
            patch(share::update_share).delete(share::delete_share),
        )
        .route("/api/share/shares", get(share::list_shares))
        .route("/api/share/shares/{share_id}", get(share::get_share))
}
