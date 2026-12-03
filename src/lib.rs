//! Home trainer web app: journeys, rides and workouts for a Van Rysel D500 (FTMS).

pub mod config;
mod pages;
mod render;

use axum::{Router, routing::get};
use tower_http::services::ServeDir;
use tower_http::trace::TraceLayer;

pub use config::Config;

/// Directory served under `/static` (compiled CSS, vendored JS), relative to the working directory.
const STATIC_DIR: &str = "static";

/// Builds the application router.
pub fn app() -> Router {
    Router::new()
        .route("/", get(pages::home))
        .route("/healthz", get(healthz))
        .nest_service("/static", ServeDir::new(STATIC_DIR))
        .layer(TraceLayer::new_for_http())
}

/// Liveness probe for the Docker healthcheck.
async fn healthz() -> &'static str {
    "ok"
}
