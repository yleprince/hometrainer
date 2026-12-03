//! Server-rendered pages.

use askama::Template;
use axum::extract::State;
use axum::response::Response;

use crate::AppState;
use crate::auth::CurrentUser;
use crate::journeys::{JourneySummary, user_journeys};
use crate::render::{internal_error, render};

#[derive(Template)]
#[template(path = "home.html")]
struct Home {
    user: CurrentUser,
    active: Option<JourneySummary>,
}

#[derive(Template)]
#[template(path = "trainer.html")]
struct Trainer {
    user: CurrentUser,
}

/// Connect the trainer and try SIM and ERG (a debugging aid for the BLE modules).
pub async fn trainer(user: CurrentUser) -> Response {
    render(&Trainer { user })
}

pub async fn home(State(state): State<AppState>, user: CurrentUser) -> Response {
    match user_journeys(&state.db, user.id).await {
        Ok(journeys) => render(&Home {
            user,
            active: journeys.into_iter().find(|j| j.active),
        }),
        Err(err) => internal_error(err),
    }
}
