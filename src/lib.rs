//! Home trainer web app: journeys, rides and workouts for a Van Rysel D500 (FTMS).

pub mod auth;
pub mod config;
pub mod db;
mod format;
pub mod journeys;
mod pages;
mod render;
mod ride;
pub mod rides;
pub mod route;
mod settings;

use std::sync::Arc;
use std::time::Duration;

use axum::extract::State;
use axum::http::StatusCode;
use axum::{Router, routing::get};
use sqlx::SqlitePool;
use tower_http::compression::CompressionLayer;
use tower_http::services::ServeDir;
use tower_http::trace::TraceLayer;

use auth::rate_limit::RateLimiter;
pub use config::Config;

/// Directory served under `/static` (compiled CSS, vendored JS), relative to the working directory.
const STATIC_DIR: &str = "static";

/// Failed logins allowed per client IP and per username, per window.
const LOGIN_MAX_FAILURES: u32 = 10;
const LOGIN_WINDOW: Duration = Duration::from_secs(15 * 60);

/// Shared by every request handler.
#[derive(Clone)]
pub struct AppState {
    pub db: SqlitePool,
    pub config: Arc<Config>,
    pub login_limiter: Arc<RateLimiter>,
}

impl AppState {
    pub fn new(db: SqlitePool, config: Config) -> Self {
        Self {
            db,
            config: Arc::new(config),
            login_limiter: Arc::new(RateLimiter::new(LOGIN_MAX_FAILURES, LOGIN_WINDOW)),
        }
    }
}

/// Builds the application router.
pub fn app(state: AppState) -> Router {
    Router::new()
        .route("/", get(pages::home))
        .route("/trainer", get(pages::trainer))
        .route("/healthz", get(healthz))
        .merge(auth::routes::router())
        .merge(settings::router())
        .merge(journeys::router())
        .merge(ride::router())
        .merge(rides::router())
        .nest_service("/static", ServeDir::new(STATIC_DIR))
        .layer(CompressionLayer::new())
        .layer(TraceLayer::new_for_http())
        .with_state(state)
}

/// Health probe for the Docker healthcheck: the server answers and the database responds.
async fn healthz(State(state): State<AppState>) -> (StatusCode, &'static str) {
    match sqlx::query("SELECT 1").execute(&state.db).await {
        Ok(_) => (StatusCode::OK, "ok"),
        Err(err) => {
            tracing::error!("health check: database error: {err}");
            (StatusCode::SERVICE_UNAVAILABLE, "database unavailable")
        }
    }
}
