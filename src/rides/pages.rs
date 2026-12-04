//! Ride history (`/rides`) and one ride's page (`/rides/{id}`) with its charts.

use askama::Template;
use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde::Serialize;
use sqlx::SqlitePool;

use crate::AppState;
use crate::auth::CurrentUser;
use crate::format;
use crate::render::{internal_error, render};

/// A ride as shown in the list and on its page.
#[derive(sqlx::FromRow)]
pub struct Ride {
    pub id: String,
    pub kind: String,
    pub started_at: i64,
    pub duration_s: i64,
    pub moving_s: i64,
    pub distance_m: f64,
    pub elevation_gain_m: f64,
    pub avg_power: Option<f64>,
    pub np: Option<f64>,
    pub tss: Option<f64>,
    pub avg_cadence: Option<f64>,
    pub max_power: Option<i64>,
    pub journey_id: Option<i64>,
    pub journey_name: Option<String>,
    pub start_m: Option<f64>,
    pub end_m: Option<f64>,
}

const DASH: &str = "–";

fn or_dash<T>(value: Option<T>, show: impl Fn(T) -> String) -> String {
    value.map(show).unwrap_or_else(|| DASH.to_owned())
}

impl Ride {
    pub fn iso(&self) -> String {
        format::iso_utc(self.started_at)
    }

    pub fn when(&self) -> String {
        format::datetime_utc(self.started_at)
    }

    pub fn km(&self) -> String {
        format!("{:.1}", self.distance_m / 1000.0)
    }

    pub fn time(&self) -> String {
        format::duration(self.duration_s)
    }

    pub fn moving(&self) -> String {
        format::duration(self.moving_s)
    }

    /// Average virtual speed while moving.
    pub fn speed(&self) -> String {
        if self.moving_s == 0 {
            return DASH.to_owned();
        }
        format!("{:.1}", self.distance_m / self.moving_s as f64 * 3.6)
    }

    pub fn climb(&self) -> String {
        format!("{:.0}", self.elevation_gain_m)
    }

    pub fn avg_power(&self) -> String {
        or_dash(self.avg_power, |w| format!("{w:.0}"))
    }

    pub fn np(&self) -> String {
        or_dash(self.np, |w| format!("{w:.0}"))
    }

    pub fn max_power(&self) -> String {
        or_dash(self.max_power, |w| w.to_string())
    }

    pub fn cadence(&self) -> String {
        or_dash(self.avg_cadence, |c| format!("{c:.0}"))
    }

    pub fn tss(&self) -> String {
        or_dash(self.tss, |t| format!("{t:.0}"))
    }

    /// The stat tiles of the ride page: label, value, unit.
    pub fn tiles(&self) -> [(&'static str, String, &'static str); 8] {
        [
            ("Distance", self.km(), "km"),
            ("Time", self.time(), ""),
            ("Avg speed", self.speed(), "km/h"),
            ("Climbing", self.climb(), "m"),
            ("Avg power", self.avg_power(), "W"),
            ("Normalized power", self.np(), "W"),
            ("Max power", self.max_power(), "W"),
            ("Avg cadence", self.cadence(), "rpm"),
        ]
    }

    pub fn mode(&self) -> &'static str {
        match self.kind.as_str() {
            "sim" => "Journey ride",
            "erg" => "Workout",
            _ => "Outdoor ride",
        }
    }

    /// Kilometres this ride moved the journey forward.
    pub fn journey_km(&self) -> String {
        match (self.start_m, self.end_m) {
            (Some(start), Some(end)) => format!("{:.1}", (end - start) / 1000.0),
            _ => DASH.to_owned(),
        }
    }

    /// Where the ride started and ended on the journey, `12.3 → 45.6 km`.
    pub fn journey_span(&self) -> String {
        match (self.start_m, self.end_m) {
            (Some(start), Some(end)) => format!("{:.1} → {:.1} km", start / 1000.0, end / 1000.0),
            _ => String::new(),
        }
    }
}

/// `SELECT` of a [`Ride`] followed by `$rest` (a string literal).
macro_rules! select_rides {
    ($rest:literal) => {
        concat!(
            "SELECT r.id, r.kind, r.started_at, r.duration_s, r.moving_s, r.distance_m,
                    r.elevation_gain_m, r.avg_power, r.np, r.tss, r.avg_cadence, r.max_power,
                    r.journey_id, j.name AS journey_name, r.start_m, r.end_m
             FROM rides r LEFT JOIN journeys j ON j.id = r.journey_id ",
            $rest
        )
    };
}

/// The user's rides, newest first.
pub async fn user_rides(db: &SqlitePool, user_id: i64) -> sqlx::Result<Vec<Ride>> {
    sqlx::query_as(select_rides!(
        "WHERE r.user_id = ? ORDER BY r.started_at DESC, r.uploaded_at DESC"
    ))
    .bind(user_id)
    .fetch_all(db)
    .await
}

/// One of the user's rides.
pub async fn user_ride(db: &SqlitePool, user_id: i64, id: &str) -> sqlx::Result<Option<Ride>> {
    sqlx::query_as(select_rides!("WHERE r.user_id = ? AND r.id = ?"))
        .bind(user_id)
        .bind(id.to_ascii_lowercase())
        .fetch_optional(db)
        .await
}

#[derive(Template)]
#[template(path = "rides.html")]
struct ListPage {
    user: CurrentUser,
    rides: Vec<Ride>,
}

#[derive(Template)]
#[template(path = "ride_detail.html")]
struct RidePage {
    user: CurrentUser,
    ride: Ride,
}

fn not_found() -> Response {
    (StatusCode::NOT_FOUND, "ride not found").into_response()
}

pub async fn list_page(State(state): State<AppState>, user: CurrentUser) -> Response {
    match user_rides(&state.db, user.id).await {
        Ok(rides) => render(&ListPage { user, rides }),
        Err(err) => internal_error(err),
    }
}

pub async fn ride_page(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(id): Path<String>,
) -> Response {
    match user_ride(&state.db, user.id, &id).await {
        Ok(Some(ride)) => render(&RidePage { user, ride }),
        Ok(None) => not_found(),
        Err(err) => internal_error(err),
    }
}

/// The samples for the charts, one array per column.
#[derive(Serialize, Default)]
struct SamplesJson {
    t: Vec<i64>,
    power: Vec<Option<i64>>,
    cadence: Vec<Option<f64>>,
    speed_kmh: Vec<f64>,
    dist_m: Vec<f64>,
}

type SampleRow = (i64, Option<i64>, Option<f64>, f64, f64);

pub async fn samples_json(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(id): Path<String>,
) -> Response {
    let id = id.to_ascii_lowercase();
    let owned: Option<i64> =
        match sqlx::query_scalar("SELECT 1 FROM rides WHERE id = ? AND user_id = ?")
            .bind(&id)
            .bind(user.id)
            .fetch_optional(&state.db)
            .await
        {
            Ok(owned) => owned,
            Err(err) => return internal_error(err),
        };
    if owned.is_none() {
        return not_found();
    }
    let rows: Vec<SampleRow> = match sqlx::query_as(
        "SELECT t, power, cadence, speed_kmh, dist_m FROM ride_samples WHERE ride_id = ? ORDER BY t",
    )
    .bind(&id)
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => rows,
        Err(err) => return internal_error(err),
    };
    let mut json = SamplesJson::default();
    for (t, power, cadence, speed_kmh, dist_m) in rows {
        json.t.push(t);
        json.power.push(power);
        json.cadence.push(cadence);
        json.speed_kmh.push(speed_kmh);
        json.dist_m.push(dist_m);
    }
    Json(json).into_response()
}
