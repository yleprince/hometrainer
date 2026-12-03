//! Shared helpers for the integration tests.
#![allow(dead_code)]

use axum::Router;
use hometrainer::{AppState, Config, db};

/// The app on a fresh in-memory database with the default configuration.
pub async fn app() -> Router {
    hometrainer::app(state().await)
}

pub async fn state() -> AppState {
    let db = db::connect_in_memory().await.expect("in-memory database");
    AppState::new(db, Config::from_lookup(|_| None).expect("default config"))
}
