//! The ride screen: a full-screen map that follows the rider along their journey.

use askama::Template;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::{Json, Router, routing::get};
use serde::{Deserialize, Serialize};

use crate::AppState;
use crate::auth::CurrentUser;
use crate::journeys::{JourneySummary, user_journey, user_journeys};
use crate::render::{internal_error, render};
use crate::rides::journey_progress_m;
use crate::settings::load_profile;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/ride", get(ride_page))
        .route("/api/journeys/{id}/position", get(position_json))
}

#[derive(Template)]
#[template(path = "ride.html")]
struct RidePage {
    user: CurrentUser,
    journeys: Vec<JourneySummary>,
    selected: Option<i64>,
    /// Empty when the profile has no weight (the page then uses a default).
    rider_kg: String,
    bike_kg: f64,
    difficulty: f64,
}

impl RidePage {
    /// Up to two letters for the avatar.
    fn initials(&self) -> String {
        self.user
            .username
            .chars()
            .filter(char::is_ascii_alphanumeric)
            .take(2)
            .collect::<String>()
            .to_uppercase()
    }
}

#[derive(Deserialize)]
struct RideQuery {
    journey: Option<i64>,
}

async fn ride_page(
    State(state): State<AppState>,
    user: CurrentUser,
    Query(query): Query<RideQuery>,
) -> Response {
    let (journeys, profile) = match tokio::try_join!(
        user_journeys(&state.db, user.id),
        load_profile(&state, user.id)
    ) {
        Ok(loaded) => loaded,
        Err(err) => return internal_error(err),
    };
    // The journey asked for, else the active one, else the newest.
    let selected = query
        .journey
        .filter(|id| journeys.iter().any(|j| j.id == *id))
        .or_else(|| journeys.iter().find(|j| j.active).map(|j| j.id))
        .or_else(|| journeys.first().map(|j| j.id));
    render(&RidePage {
        user,
        journeys,
        selected,
        rider_kg: profile.weight_kg.map(|w| w.to_string()).unwrap_or_default(),
        bike_kg: profile.bike_weight_kg,
        difficulty: profile.sim_difficulty,
    })
}

/// Where the next ride starts on a journey.
#[derive(Serialize)]
struct Position {
    journey_id: i64,
    total_m: f64,
    /// Metres from the start: what the user's uploaded rides covered.
    position_m: f64,
}

async fn position_json(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(id): Path<i64>,
) -> Response {
    let journey = match user_journey(&state.db, user.id, id).await {
        Ok(Some(journey)) => journey,
        Ok(None) => return (StatusCode::NOT_FOUND, "journey not found").into_response(),
        Err(err) => return internal_error(err),
    };
    match journey_progress_m(&state.db, user.id, id).await {
        Ok(done) => Json(Position {
            journey_id: id,
            total_m: journey.total_m,
            position_m: done.min(journey.total_m),
        })
        .into_response(),
        Err(err) => internal_error(err),
    }
}
