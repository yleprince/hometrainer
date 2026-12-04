//! Recorded rides: the upload API, the history and ride pages, and the journey progress
//! they add up to.

pub mod pages;
pub mod stats;
mod upload;

use axum::extract::DefaultBodyLimit;
use axum::{Router, routing::get, routing::post};
use sqlx::{Executor, Sqlite};

use crate::AppState;

/// A 24 h ride is about 4 MB of JSON.
pub const MAX_UPLOAD_BYTES: usize = 16 * 1024 * 1024;

pub fn router() -> Router<AppState> {
    Router::new()
        .route(
            "/api/rides",
            post(upload::upload).layer(DefaultBodyLimit::max(MAX_UPLOAD_BYTES)),
        )
        .route("/rides", get(pages::list_page))
        .route("/rides/{id}", get(pages::ride_page))
        .route("/api/rides/{id}/samples", get(pages::samples_json))
}

/// How far the user has ridden along a journey: the sum of their rides' contributions.
pub async fn journey_progress_m<'e>(
    db: impl Executor<'e, Database = Sqlite>,
    user_id: i64,
    journey_id: i64,
) -> sqlx::Result<f64> {
    sqlx::query_scalar(
        "SELECT COALESCE(SUM(end_m - start_m), 0.0) FROM rides
         WHERE user_id = ? AND journey_id = ?",
    )
    .bind(user_id)
    .bind(journey_id)
    .fetch_one(db)
    .await
}
