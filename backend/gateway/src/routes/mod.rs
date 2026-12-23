pub mod blog;
pub mod health;
pub mod home;
pub mod seo;
pub mod share;

use std::sync::Arc;

use axum::routing::get;
use axum::Router;

use crate::AppState;

pub fn router() -> Router<Arc<AppState>> {
    Router::new()
        // Health checks
        .route("/health", get(health::gateway_health))
        .route("/api/health", get(health::api_health))
        .route("/api/health/db", get(health::api_health_db))
        // Home (public read)
        .route("/api/home/config", get(home::get_config))
        .route("/api/home/about", get(home::get_about))
        // Blog (public read) — /archive/all MUST precede /archive/{year}
        .route("/api/blog/posts", get(blog::list_posts))
        .route("/api/blog/posts/{slug}", get(blog::get_post))
        .route("/api/blog/categories", get(blog::list_categories))
        .route("/api/blog/tags", get(blog::list_tags))
        .route("/api/blog/archive", get(blog::list_archive))
        .route("/api/blog/archive/all", get(blog::list_archive_grouped))
        .route("/api/blog/archive/{year}", get(blog::list_archive_year))
        // SEO & RSS (root paths)
        .route("/sitemap.xml", get(seo::sitemap))
        .route("/robots.txt", get(seo::robots))
        .route("/feed.xml", get(seo::feed))
        // Share (public read)
        .route("/api/share/shares", get(share::list_shares))
        .route("/api/share/shares/{share_id}", get(share::get_share))
}
