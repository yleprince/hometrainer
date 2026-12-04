//! Journeys: GPX upload, the list, the map page and the processed route as JSON.

use askama::Template;
use axum::extract::multipart::MultipartError;
use axum::extract::{DefaultBodyLimit, Multipart, Path, State};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Redirect, Response};
use axum::{Json, Router, routing::get, routing::post};
use serde::Serialize;
use sqlx::{QueryBuilder, Sqlite, SqlitePool};

use crate::AppState;
use crate::auth::CurrentUser;
use crate::format;
use crate::render::{internal_error, render, render_status};
use crate::route::{self, Route};

/// Largest accepted upload (a GPX of a long, dense track is a few MB).
pub const MAX_UPLOAD_BYTES: usize = 32 * 1024 * 1024;
const MAX_NAME_CHARS: usize = 100;
/// Points per INSERT: 7 binds each must stay under SQLite's 32,766 variables.
const INSERT_CHUNK: usize = 32_766 / 7;

pub fn router() -> Router<AppState> {
    Router::new()
        .route(
            "/journeys",
            get(list_page)
                .post(upload)
                .layer(DefaultBodyLimit::max(MAX_UPLOAD_BYTES)),
        )
        .route("/journeys/{id}", get(journey_page))
        .route("/journeys/{id}/activate", post(activate))
        .route("/api/journeys/{id}/route", get(route_json))
}

/// A journey as listed for its member, with how far they have ridden along it.
pub struct JourneySummary {
    pub id: i64,
    pub name: String,
    pub total_m: f64,
    pub elevation_gain_m: f64,
    pub active: bool,
    /// What the member's rides covered, capped at `total_m`.
    pub done_m: f64,
}

impl JourneySummary {
    pub fn km(&self) -> String {
        format!("{:.1}", self.total_m / 1000.0)
    }

    pub fn gain(&self) -> String {
        format!("{:.0}", self.elevation_gain_m)
    }

    pub fn done_km(&self) -> String {
        format!("{:.1}", self.done_m / 1000.0)
    }

    pub fn left_km(&self) -> String {
        format!("{:.1}", (self.total_m - self.done_m).max(0.0) / 1000.0)
    }

    /// 0 to 1.
    pub fn progress(&self) -> f64 {
        if self.total_m > 0.0 {
            (self.done_m / self.total_m).clamp(0.0, 1.0)
        } else {
            0.0
        }
    }

    /// `42.3`, without the `%`.
    pub fn percent(&self) -> String {
        format!("{:.1}", self.progress() * 100.0)
    }

    pub fn complete(&self) -> bool {
        self.total_m - self.done_m < 0.5
    }
}

type SummaryRow = (i64, String, f64, f64, String, f64);

fn summary((id, name, total_m, elevation_gain_m, status, done_m): SummaryRow) -> JourneySummary {
    JourneySummary {
        id,
        name,
        total_m,
        elevation_gain_m,
        active: status == "active",
        done_m: done_m.min(total_m),
    }
}

/// Columns of a [`SummaryRow`], for `journeys j JOIN journey_members m`.
macro_rules! summary_columns {
    () => {
        "j.id, j.name, j.total_m, j.elevation_gain_m, m.status,
         (SELECT COALESCE(SUM(r.end_m - r.start_m), 0.0) FROM rides r
          WHERE r.journey_id = j.id AND r.user_id = m.user_id)"
    };
}

/// The user's journeys, the active one first, then the newest.
pub async fn user_journeys(db: &SqlitePool, user_id: i64) -> sqlx::Result<Vec<JourneySummary>> {
    let rows: Vec<SummaryRow> = sqlx::query_as(concat!(
        "SELECT ",
        summary_columns!(),
        " FROM journeys j JOIN journey_members m ON m.journey_id = j.id
         WHERE m.user_id = ?
         ORDER BY m.status = 'active' DESC, j.created_at DESC, j.id DESC",
    ))
    .bind(user_id)
    .fetch_all(db)
    .await?;
    Ok(rows.into_iter().map(summary).collect())
}

/// One journey, if the user is a member of it.
pub async fn user_journey(
    db: &SqlitePool,
    user_id: i64,
    journey_id: i64,
) -> sqlx::Result<Option<JourneySummary>> {
    let row: Option<SummaryRow> = sqlx::query_as(concat!(
        "SELECT ",
        summary_columns!(),
        " FROM journeys j JOIN journey_members m ON m.journey_id = j.id
         WHERE m.user_id = ? AND j.id = ?",
    ))
    .bind(user_id)
    .bind(journey_id)
    .fetch_optional(db)
    .await?;
    Ok(row.map(summary))
}

#[derive(Template)]
#[template(path = "journeys.html")]
struct ListPage {
    user: CurrentUser,
    journeys: Vec<JourneySummary>,
    error: Option<String>,
    name: String,
}

#[derive(Template)]
#[template(path = "journey.html")]
struct JourneyPage {
    user: CurrentUser,
    journey: JourneySummary,
    /// The user's rides along it, in route order.
    contributions: Vec<Contribution>,
}

/// The stretch of a journey one ride covered.
#[derive(sqlx::FromRow)]
pub struct Contribution {
    pub id: String,
    pub started_at: i64,
    pub start_m: f64,
    pub end_m: f64,
}

impl Contribution {
    pub fn iso(&self) -> String {
        format::iso_utc(self.started_at)
    }

    pub fn when(&self) -> String {
        format::datetime_utc(self.started_at)
    }

    pub fn km(&self) -> String {
        format!("{:.1}", (self.end_m - self.start_m) / 1000.0)
    }

    /// `12.3 → 45.6 km`.
    pub fn span(&self) -> String {
        format!(
            "{:.1} → {:.1} km",
            self.start_m / 1000.0,
            self.end_m / 1000.0
        )
    }
}

/// The user's rides that moved them along a journey, in route order.
pub async fn contributions(
    db: &SqlitePool,
    user_id: i64,
    journey_id: i64,
) -> sqlx::Result<Vec<Contribution>> {
    sqlx::query_as(
        "SELECT id, started_at, start_m, end_m FROM rides
         WHERE journey_id = ? AND user_id = ? AND end_m > start_m
         ORDER BY start_m, started_at",
    )
    .bind(journey_id)
    .bind(user_id)
    .fetch_all(db)
    .await
}

async fn list_page(State(state): State<AppState>, user: CurrentUser) -> Response {
    match user_journeys(&state.db, user.id).await {
        Ok(journeys) => render(&ListPage {
            user,
            journeys,
            error: None,
            name: String::new(),
        }),
        Err(err) => internal_error(err),
    }
}

fn not_found() -> Response {
    (StatusCode::NOT_FOUND, "journey not found").into_response()
}

async fn journey_page(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(id): Path<i64>,
) -> Response {
    let journey = match user_journey(&state.db, user.id, id).await {
        Ok(Some(journey)) => journey,
        Ok(None) => return not_found(),
        Err(err) => return internal_error(err),
    };
    match contributions(&state.db, user.id, id).await {
        Ok(contributions) => render(&JourneyPage {
            user,
            journey,
            contributions,
        }),
        Err(err) => internal_error(err),
    }
}

/// What the upload form sent.
#[derive(Default)]
struct Upload {
    name: String,
    file_name: Option<String>,
    gpx: Vec<u8>,
}

async fn read_upload(mut multipart: Multipart) -> Result<Upload, MultipartError> {
    let mut upload = Upload::default();
    while let Some(field) = multipart.next_field().await? {
        match field.name() {
            Some("name") => upload.name = field.text().await?.trim().to_owned(),
            Some("gpx") => {
                upload.file_name = field.file_name().map(str::to_owned);
                upload.gpx = field.bytes().await?.to_vec();
            }
            _ => {}
        }
    }
    Ok(upload)
}

/// The name typed in the form, else the one in the GPX, else the file name.
fn journey_name(upload: &Upload, route: &Route) -> String {
    let file_stem = upload
        .file_name
        .as_deref()
        .map(|f| f.rsplit(['/', '\\']).next().unwrap_or(f))
        .map(|f| {
            f.strip_suffix(".gpx")
                .or(f.strip_suffix(".GPX"))
                .unwrap_or(f)
        })
        .map(str::trim)
        .filter(|f| !f.is_empty());
    let name = [Some(upload.name.as_str()), route.name.as_deref(), file_stem]
        .into_iter()
        .flatten()
        .find(|n| !n.is_empty())
        .unwrap_or("Journey");
    name.chars().take(MAX_NAME_CHARS).collect()
}

async fn upload(
    State(state): State<AppState>,
    user: CurrentUser,
    multipart: Multipart,
) -> Response {
    let fail = async |status: StatusCode, error: String, name: String| -> Response {
        match user_journeys(&state.db, user.id).await {
            Ok(journeys) => render_status(
                status,
                &ListPage {
                    user: user.clone(),
                    journeys,
                    error: Some(error),
                    name,
                },
            ),
            Err(err) => internal_error(err),
        }
    };

    let upload = match read_upload(multipart).await {
        Ok(upload) => upload,
        Err(err) if err.status() == StatusCode::PAYLOAD_TOO_LARGE => {
            let max_mb = MAX_UPLOAD_BYTES / 1024 / 1024;
            return fail(
                StatusCode::PAYLOAD_TOO_LARGE,
                format!("This file is too large (at most {max_mb} MB)."),
                String::new(),
            )
            .await;
        }
        Err(err) => {
            return fail(
                StatusCode::BAD_REQUEST,
                format!("The upload failed: {}.", err.body_text()),
                String::new(),
            )
            .await;
        }
    };
    if upload.name.chars().count() > MAX_NAME_CHARS {
        let error = format!("The name must be at most {MAX_NAME_CHARS} characters.");
        return fail(StatusCode::UNPROCESSABLE_ENTITY, error, upload.name).await;
    }
    if upload.gpx.is_empty() {
        let error = "Choose a GPX file.".to_owned();
        return fail(StatusCode::UNPROCESSABLE_ENTITY, error, upload.name).await;
    }

    let gpx = upload.gpx.clone();
    let route = match tokio::task::spawn_blocking(move || route::process_gpx(&gpx)).await {
        Ok(Ok(route)) => route,
        Ok(Err(err)) => {
            return fail(
                StatusCode::UNPROCESSABLE_ENTITY,
                err.to_string(),
                upload.name,
            )
            .await;
        }
        Err(err) => return internal_error(err),
    };

    let name = journey_name(&upload, &route);
    match create_journey(&state.db, user.id, &name, &route, &upload.gpx).await {
        Ok(id) => {
            tracing::info!(
                journey_id = id,
                user_id = user.id,
                points = route.points.len(),
                km = route.total_m / 1000.0,
                "journey uploaded"
            );
            Redirect::to(&format!("/journeys/{id}")).into_response()
        }
        Err(err) => internal_error(err),
    }
}

/// Stores a processed journey with the user as its member: active if they have no active
/// journey yet, else queued at the end.
pub async fn create_journey(
    db: &SqlitePool,
    user_id: i64,
    name: &str,
    route: &Route,
    gpx: &[u8],
) -> sqlx::Result<i64> {
    let mut tx = db.begin().await?;
    let id: i64 = sqlx::query_scalar(
        "INSERT INTO journeys (name, created_by, total_m, elevation_gain_m, gpx_original)
         VALUES (?, ?, ?, ?, ?) RETURNING id",
    )
    .bind(name)
    .bind(user_id)
    .bind(route.total_m)
    .bind(route.elevation_gain_m)
    .bind(gpx)
    .fetch_one(&mut *tx)
    .await?;

    for (chunk_no, chunk) in route.points.chunks(INSERT_CHUNK).enumerate() {
        let mut insert: QueryBuilder<Sqlite> = QueryBuilder::new(
            "INSERT INTO journey_points (journey_id, idx, lat, lon, ele_smoothed, cum_m, grade) ",
        );
        insert.push_values(chunk.iter().enumerate(), |mut row, (i, p)| {
            row.push_bind(id)
                .push_bind((chunk_no * INSERT_CHUNK + i) as i64)
                .push_bind(p.lat)
                .push_bind(p.lon)
                .push_bind(p.ele)
                .push_bind(p.cum_m)
                .push_bind(p.grade);
        });
        insert.build().execute(&mut *tx).await?;
    }

    sqlx::query(
        "INSERT INTO journey_members (journey_id, user_id, queue_pos, status)
         VALUES (?1, ?2,
                 (SELECT COALESCE(MAX(queue_pos), 0) + 1 FROM journey_members WHERE user_id = ?2),
                 CASE WHEN EXISTS (SELECT 1 FROM journey_members
                                   WHERE user_id = ?2 AND status = 'active')
                      THEN 'queued' ELSE 'active' END)",
    )
    .bind(id)
    .bind(user_id)
    .execute(&mut *tx)
    .await?;

    tx.commit().await?;
    Ok(id)
}

/// Makes a journey the user's active one; the previously active one goes back to the queue.
async fn activate(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(id): Path<i64>,
) -> Response {
    let result = async {
        let mut tx = state.db.begin().await?;
        let member: Option<i64> = sqlx::query_scalar(
            "SELECT 1 FROM journey_members WHERE journey_id = ? AND user_id = ?",
        )
        .bind(id)
        .bind(user.id)
        .fetch_optional(&mut *tx)
        .await?;
        if member.is_none() {
            return Ok(false);
        }
        sqlx::query(
            "UPDATE journey_members SET status = 'queued'
             WHERE user_id = ? AND status = 'active' AND journey_id <> ?",
        )
        .bind(user.id)
        .bind(id)
        .execute(&mut *tx)
        .await?;
        sqlx::query(
            "UPDATE journey_members SET status = 'active', finished_at = NULL
             WHERE journey_id = ? AND user_id = ?",
        )
        .bind(id)
        .bind(user.id)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok::<_, sqlx::Error>(true)
    }
    .await;
    match result {
        Ok(true) => Redirect::to(&format!("/journeys/{id}")).into_response(),
        Ok(false) => not_found(),
        Err(err) => internal_error(err),
    }
}

/// The processed route for the map and the ride screen. Points are compact arrays:
/// `[lat, lon, ele_m, cum_m, grade_percent]`.
#[derive(Serialize)]
struct RouteJson {
    id: i64,
    name: String,
    total_m: f64,
    elevation_gain_m: f64,
    points: Vec<[f64; 5]>,
}

fn round(value: f64, decimals: i32) -> f64 {
    let factor = 10f64.powi(decimals);
    (value * factor).round() / factor
}

async fn route_json(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(id): Path<i64>,
) -> Response {
    let journey = match user_journey(&state.db, user.id, id).await {
        Ok(Some(journey)) => journey,
        Ok(None) => return not_found(),
        Err(err) => return internal_error(err),
    };
    let rows: Vec<(f64, f64, f64, f64, f64)> = match sqlx::query_as(
        "SELECT lat, lon, ele_smoothed, cum_m, grade FROM journey_points
         WHERE journey_id = ? ORDER BY idx",
    )
    .bind(id)
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => rows,
        Err(err) => return internal_error(err),
    };
    let points = rows
        .into_iter()
        .map(|(lat, lon, ele, cum_m, grade)| {
            [
                round(lat, 6),
                round(lon, 6),
                round(ele, 1),
                round(cum_m, 1),
                round(grade, 2),
            ]
        })
        .collect();
    let body = RouteJson {
        id,
        name: journey.name,
        total_m: round(journey.total_m, 1),
        elevation_gain_m: round(journey.elevation_gain_m, 0),
        points,
    };
    // A journey's route never changes once uploaded.
    (
        [(header::CACHE_CONTROL, "private, max-age=86400")],
        Json(body),
    )
        .into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn route(name: Option<&str>) -> Route {
        Route {
            name: name.map(str::to_owned),
            points: Vec::new(),
            total_m: 0.0,
            elevation_gain_m: 0.0,
        }
    }

    fn upload(name: &str, file_name: Option<&str>) -> Upload {
        Upload {
            name: name.to_owned(),
            file_name: file_name.map(str::to_owned),
            gpx: Vec::new(),
        }
    }

    #[test]
    fn names_come_from_the_form_then_the_gpx_then_the_file() {
        let paris_brest = route(Some("Paris-Brest"));
        assert_eq!(
            journey_name(&upload("My trip", Some("a.gpx")), &paris_brest),
            "My trip"
        );
        assert_eq!(
            journey_name(&upload("", Some("a.gpx")), &paris_brest),
            "Paris-Brest"
        );
        assert_eq!(
            journey_name(
                &upload("", Some(r"C:\routes\Tour de Bretagne.GPX")),
                &route(None)
            ),
            "Tour de Bretagne"
        );
        assert_eq!(journey_name(&upload("", None), &route(None)), "Journey");
        assert_eq!(
            journey_name(&upload("", None), &route(Some(&"x".repeat(150)))).len(),
            MAX_NAME_CHARS
        );
    }
}
