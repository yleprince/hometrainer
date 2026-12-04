//! `POST /api/rides`: a ride recorded on the device. The id comes from the client, so a
//! retried upload stores the ride once.

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde::{Deserialize, Serialize};
use sqlx::{QueryBuilder, Sqlite};

use super::stats::{self, Sample};
use crate::AppState;
use crate::auth::{CurrentUser, unix_now};
use crate::journeys::user_journey;
use crate::render::internal_error;
use crate::route::STEP_M;
use crate::settings::load_profile;

/// 24 hours of 1 Hz samples.
pub const MAX_SAMPLES: usize = 86_400;
/// Samples per INSERT: 7 binds each must stay under SQLite's 32,766 variables.
const INSERT_CHUNK: usize = 32_766 / 7;

/// `[t, power, cadence, speed_kmh, dist_m, grade]`; power, cadence and grade may be null.
type SampleRow = (i64, Option<i64>, Option<f64>, f64, f64, Option<f64>);

#[derive(Deserialize)]
pub struct RideUpload {
    /// A UUID made by the client.
    id: String,
    /// `sim` or `erg`.
    kind: String,
    journey_id: Option<i64>,
    /// Unix seconds.
    started_at: i64,
    samples: Vec<SampleRow>,
}

#[derive(Serialize, Debug)]
pub struct Uploaded {
    pub id: String,
    pub url: String,
    pub distance_m: f64,
    pub journey_id: Option<i64>,
    pub start_m: Option<f64>,
    pub end_m: Option<f64>,
    /// False when the ride had been uploaded before.
    pub created: bool,
}

#[derive(Serialize)]
struct ApiError {
    error: String,
}

fn unprocessable(error: impl Into<String>) -> Response {
    let body = Json(ApiError {
        error: error.into(),
    });
    (StatusCode::UNPROCESSABLE_ENTITY, body).into_response()
}

/// `xxxxxxxx-xxxx-xxxx-xxxx-xxxxxxxxxxxx`, hex digits in any case.
fn is_uuid(id: &str) -> bool {
    id.len() == 36
        && id.char_indices().all(|(i, c)| match i {
            8 | 13 | 18 | 23 => c == '-',
            _ => c.is_ascii_hexdigit(),
        })
}

/// Checks the upload and returns its samples.
fn validate(upload: &RideUpload, now: i64) -> Result<Vec<Sample>, String> {
    if !is_uuid(&upload.id) {
        return Err("id must be a UUID".into());
    }
    if !matches!(upload.kind.as_str(), "sim" | "erg") {
        return Err("kind must be sim or erg".into());
    }
    // Not before 2020, not more than a day ahead of the server clock.
    if !(1_577_836_800..=now + 86_400).contains(&upload.started_at) {
        return Err("started_at is out of range".into());
    }
    if upload.samples.is_empty() {
        return Err("a ride needs samples".into());
    }
    if upload.samples.len() > MAX_SAMPLES {
        return Err(format!("at most {MAX_SAMPLES} samples"));
    }

    let mut samples = Vec::with_capacity(upload.samples.len());
    let mut previous: Option<Sample> = None;
    for (i, &(t, power, cadence, speed_kmh, dist_m, grade)) in upload.samples.iter().enumerate() {
        let bad = |what: &str| Err(format!("sample {i}: {what}"));
        let in_range = |v: f64, min: f64, max: f64| v.is_finite() && (min..=max).contains(&v);
        if !(0..=2 * MAX_SAMPLES as i64).contains(&t) {
            return bad("bad time");
        }
        if power.is_some_and(|p| !(0..=3000).contains(&p)) {
            return bad("bad power");
        }
        if cadence.is_some_and(|c| !in_range(c, 0.0, 300.0)) {
            return bad("bad cadence");
        }
        if !in_range(speed_kmh, 0.0, 150.0) {
            return bad("bad speed");
        }
        if !in_range(dist_m, 0.0, 5_000_000.0) {
            return bad("bad distance");
        }
        if grade.is_some_and(|g| !in_range(g, -50.0, 50.0)) {
            return bad("bad grade");
        }
        if let Some(prev) = previous {
            if t <= prev.t {
                return bad("times must increase");
            }
            if dist_m < prev.dist_m {
                return bad("distance must not decrease");
            }
        }
        let sample = Sample {
            t,
            power,
            cadence,
            speed_kmh,
            dist_m,
            grade,
        };
        samples.push(sample);
        previous = Some(sample);
    }
    Ok(samples)
}

/// `user_id, distance_m, journey_id, start_m, end_m` of a stored ride.
type StoredRide = (i64, f64, Option<i64>, Option<f64>, Option<f64>);

/// The answer to a repeated upload of a stored ride (None: no such ride yet).
async fn existing(state: &AppState, user_id: i64, id: &str) -> sqlx::Result<Option<Response>> {
    let row: Option<StoredRide> = sqlx::query_as(
        "SELECT user_id, distance_m, journey_id, start_m, end_m FROM rides WHERE id = ?",
    )
    .bind(id)
    .fetch_optional(&state.db)
    .await?;
    Ok(row.map(|(owner, distance_m, journey_id, start_m, end_m)| {
        if owner != user_id {
            return (StatusCode::CONFLICT, "this ride id is taken").into_response();
        }
        Json(Uploaded {
            id: id.to_owned(),
            url: format!("/rides/{id}"),
            distance_m,
            journey_id,
            start_m,
            end_m,
            created: false,
        })
        .into_response()
    }))
}

pub async fn upload(
    State(state): State<AppState>,
    user: CurrentUser,
    Json(upload): Json<RideUpload>,
) -> Response {
    let samples = match validate(&upload, unix_now()) {
        Ok(samples) => samples,
        Err(error) => return unprocessable(error),
    };
    let id = upload.id.to_ascii_lowercase();
    match existing(&state, user.id, &id).await {
        Ok(Some(response)) => return response,
        Ok(None) => {}
        Err(err) => return internal_error(err),
    }

    let summary = stats::summarize(&samples);
    let (profile, journey) = match tokio::try_join!(load_profile(&state, user.id), async {
        match upload.journey_id {
            Some(journey_id) => user_journey(&state.db, user.id, journey_id).await,
            None => Ok(None),
        }
    }) {
        Ok(loaded) => loaded,
        Err(err) => return internal_error(err),
    };
    let tss = summary
        .np
        .zip(profile.ftp_w)
        .map(|(np, ftp)| stats::tss(summary.duration_s, np, ftp as f64));

    let result = async {
        let mut tx = state.db.begin().await?;
        // Writing first takes the database's write lock, so two uploads at once can't
        // both start where the journey stood.
        let inserted: Option<String> = sqlx::query_scalar(
            "INSERT INTO rides (id, user_id, kind, started_at, duration_s, moving_s, distance_m,
                                elevation_gain_m, avg_power, np, tss, avg_cadence, max_power)
             VALUES (?, ?, ?, ?, ?, ?, ?, 0, ?, ?, ?, ?, ?)
             ON CONFLICT (id) DO NOTHING RETURNING id",
        )
        .bind(&id)
        .bind(user.id)
        .bind(&upload.kind)
        .bind(upload.started_at)
        .bind(summary.duration_s)
        .bind(summary.moving_s)
        .bind(summary.distance_m)
        .bind(summary.avg_power)
        .bind(summary.np)
        .bind(tss)
        .bind(summary.avg_cadence)
        .bind(summary.max_power)
        .fetch_optional(&mut *tx)
        .await?;
        if inserted.is_none() {
            return Ok(None); // uploaded meanwhile
        }

        // The ride continues the journey where the user's earlier rides left it.
        let (journey_id, start_m, end_m, gain) = match &journey {
            Some(journey) => {
                let done = super::journey_progress_m(&mut *tx, user.id, journey.id).await?;
                let start = done.min(journey.total_m);
                let end = (start + summary.distance_m).min(journey.total_m);
                let profile: Vec<(f64, f64)> = sqlx::query_as(
                    "SELECT cum_m, ele_smoothed FROM journey_points
                     WHERE journey_id = ? AND cum_m BETWEEN ? AND ? ORDER BY idx",
                )
                .bind(journey.id)
                .bind(start - STEP_M)
                .bind(end + STEP_M)
                .fetch_all(&mut *tx)
                .await?;
                let gain = stats::climb_m(&profile, start, end);
                (Some(journey.id), Some(start), Some(end), gain)
            }
            None => (None, None, None, stats::climb_from_grades(&samples)),
        };
        sqlx::query(
            "UPDATE rides SET journey_id = ?, start_m = ?, end_m = ?, elevation_gain_m = ?
             WHERE id = ?",
        )
        .bind(journey_id)
        .bind(start_m)
        .bind(end_m)
        .bind(gain)
        .bind(&id)
        .execute(&mut *tx)
        .await?;

        for chunk in samples.chunks(INSERT_CHUNK) {
            let mut insert: QueryBuilder<Sqlite> = QueryBuilder::new(
                "INSERT INTO ride_samples (ride_id, t, power, cadence, speed_kmh, dist_m, grade) ",
            );
            insert.push_values(chunk, |mut row, s| {
                row.push_bind(&id)
                    .push_bind(s.t)
                    .push_bind(s.power)
                    .push_bind(s.cadence)
                    .push_bind(s.speed_kmh)
                    .push_bind(s.dist_m)
                    .push_bind(s.grade);
            });
            insert.build().execute(&mut *tx).await?;
        }
        tx.commit().await?;
        Ok::<_, sqlx::Error>(Some((journey_id, start_m, end_m)))
    }
    .await;

    match result {
        Ok(Some((journey_id, start_m, end_m))) => {
            tracing::info!(
                ride_id = %id,
                user_id = user.id,
                km = summary.distance_m / 1000.0,
                journey_id,
                "ride uploaded"
            );
            let body = Uploaded {
                url: format!("/rides/{id}"),
                id,
                distance_m: summary.distance_m,
                journey_id,
                start_m,
                end_m,
                created: true,
            };
            (StatusCode::CREATED, Json(body)).into_response()
        }
        Ok(None) => match existing(&state, user.id, &id).await {
            Ok(Some(response)) => response,
            Ok(None) => internal_error("ride vanished during upload"),
            Err(err) => internal_error(err),
        },
        Err(err) => internal_error(err),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "0b5e7c1e-8d4f-4a7b-9c3e-2f1a6d9e8b70";

    fn upload(samples: Vec<SampleRow>) -> RideUpload {
        RideUpload {
            id: ID.into(),
            kind: "sim".into(),
            journey_id: Some(1),
            started_at: 1_790_000_000,
            samples,
        }
    }

    #[test]
    fn uuids() {
        assert!(is_uuid(ID));
        assert!(is_uuid(&ID.to_uppercase()));
        assert!(!is_uuid("0b5e7c1e8d4f4a7b9c3e2f1a6d9e8b70"));
        assert!(!is_uuid("0b5e7c1e-8d4f-4a7b-9c3e-2f1a6d9e8bzz"));
        assert!(!is_uuid(""));
    }

    #[test]
    fn accepts_a_plain_ride() {
        let rows = (1..=5)
            .map(|t| (t, Some(200), Some(90.0), 30.0, t as f64 * 8.0, Some(1.5)))
            .collect();
        let samples = validate(&upload(rows), 1_790_000_000).unwrap();
        assert_eq!(samples.len(), 5);
        assert_eq!(samples[4].dist_m, 40.0);
    }

    #[test]
    fn rejects_bad_rides() {
        let now = 1_790_000_000;
        let ok = (1, Some(200), Some(90.0), 30.0, 8.0, Some(1.5));
        let check = |u: RideUpload| validate(&u, now).unwrap_err();

        assert!(check(upload(vec![])).contains("samples"));
        let mut u = upload(vec![ok]);
        u.id = "nope".into();
        assert!(check(u).contains("UUID"));
        let mut u = upload(vec![ok]);
        u.kind = "outdoor".into();
        assert!(check(u).contains("kind"));
        let mut u = upload(vec![ok]);
        u.started_at = now + 2 * 86_400;
        assert!(check(u).contains("started_at"));

        assert!(check(upload(vec![ok, ok])).contains("times must increase"));
        let back = (2, Some(200), None, 30.0, 4.0, None);
        assert!(check(upload(vec![ok, back])).contains("distance"));
        let watts = (2, Some(5000), None, 30.0, 9.0, None);
        assert!(check(upload(vec![ok, watts])).contains("power"));
        let nan = (2, None, Some(f64::NAN), 30.0, 9.0, None);
        assert!(check(upload(vec![ok, nan])).contains("cadence"));
        let steep = (2, None, None, 30.0, 9.0, Some(80.0));
        assert!(check(upload(vec![ok, steep])).contains("grade"));
    }
}
