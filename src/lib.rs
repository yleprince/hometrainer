//! Home trainer web app: journeys, rides and workouts for a Van Rysel D500 (FTMS).

pub mod config;

use axum::{Router, routing::get};
use tower_http::trace::TraceLayer;

pub use config::Config;

/// Builds the application router.
pub fn app() -> Router {
    Router::new()
        .route("/healthz", get(healthz))
        .layer(TraceLayer::new_for_http())
}

/// Liveness probe for the Docker healthcheck.
async fn healthz() -> &'static str {
    "ok"
}
