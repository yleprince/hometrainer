//! Shared helpers for the integration tests.
#![allow(dead_code)]

use axum::Router;
use axum::body::Body;
use axum::http::{HeaderMap, Request, StatusCode, header};
use hometrainer::{AppState, Config, auth, db};
use http_body_util::BodyExt;
use tower::ServiceExt;

/// The app on a fresh in-memory database with the default configuration.
pub async fn app() -> Router {
    hometrainer::app(state().await)
}

pub async fn state() -> AppState {
    let db = db::connect_in_memory().await.expect("in-memory database");
    AppState::new(db, Config::from_lookup(|_| None).expect("default config"))
}

pub struct TestResponse {
    pub status: StatusCode,
    pub headers: HeaderMap,
    pub body: String,
}

impl TestResponse {
    pub fn location(&self) -> &str {
        self.headers[header::LOCATION].to_str().unwrap()
    }

    /// `name=value` of the `session` cookie set by this response.
    pub fn session_cookie(&self) -> String {
        self.headers
            .get_all(header::SET_COOKIE)
            .iter()
            .map(|v| v.to_str().unwrap())
            .find(|v| v.starts_with("session="))
            .expect("a session cookie")
            .split(';')
            .next()
            .unwrap()
            .to_owned()
    }
}

pub async fn send(app: &Router, request: Request<Body>) -> TestResponse {
    let response = app.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let headers = response.headers().clone();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    TestResponse {
        status,
        headers,
        body: String::from_utf8(bytes.to_vec()).unwrap(),
    }
}

pub async fn get(app: &Router, uri: &str, cookie: Option<&str>) -> TestResponse {
    let mut request = Request::get(uri);
    if let Some(cookie) = cookie {
        request = request.header(header::COOKIE, cookie);
    }
    send(app, request.body(Body::empty()).unwrap()).await
}

/// POSTs an `application/x-www-form-urlencoded` body.
pub async fn post_form(app: &Router, uri: &str, form: &str, cookie: Option<&str>) -> TestResponse {
    let mut request =
        Request::post(uri).header(header::CONTENT_TYPE, "application/x-www-form-urlencoded");
    if let Some(cookie) = cookie {
        request = request.header(header::COOKIE, cookie);
    }
    send(app, request.body(Body::from(form.to_owned())).unwrap()).await
}

/// Creates a user directly in the database.
pub async fn create_user(state: &AppState, username: &str, password: &str) -> i64 {
    let hash = auth::password::hash(password.to_owned()).await;
    sqlx::query_scalar("INSERT INTO users (username, pw_hash) VALUES (?, ?) RETURNING id")
        .bind(username)
        .bind(hash)
        .fetch_one(&state.db)
        .await
        .unwrap()
}

/// Logs in and returns the `session=...` cookie.
pub async fn login(app: &Router, username: &str, password: &str) -> String {
    let response = post_form(
        app,
        "/login",
        &format!("username={username}&password={password}"),
        None,
    )
    .await;
    assert_eq!(response.status, StatusCode::SEE_OTHER, "{}", response.body);
    response.session_cookie()
}

/// POSTs a `multipart/form-data` body: `(field, file name, content)`; text fields have no
/// file name.
pub async fn post_multipart(
    app: &Router,
    uri: &str,
    fields: &[(&str, Option<&str>, &[u8])],
    cookie: Option<&str>,
) -> TestResponse {
    const BOUNDARY: &str = "----hometrainer-test-boundary";
    let mut body = Vec::new();
    for (name, file_name, content) in fields {
        body.extend(format!("--{BOUNDARY}\r\n").as_bytes());
        match file_name {
            Some(file_name) => body.extend(
                format!(
                    "Content-Disposition: form-data; name=\"{name}\"; filename=\"{file_name}\"\r\n\
                     Content-Type: application/gpx+xml\r\n\r\n"
                )
                .as_bytes(),
            ),
            None => body.extend(
                format!("Content-Disposition: form-data; name=\"{name}\"\r\n\r\n").as_bytes(),
            ),
        }
        body.extend(*content);
        body.extend(b"\r\n");
    }
    body.extend(format!("--{BOUNDARY}--\r\n").as_bytes());

    let mut request = Request::post(uri).header(
        header::CONTENT_TYPE,
        format!("multipart/form-data; boundary={BOUNDARY}"),
    );
    if let Some(cookie) = cookie {
        request = request.header(header::COOKIE, cookie);
    }
    send(app, request.body(Body::from(body)).unwrap()).await
}

/// The sample GPX: 1 km climbing at 5 %, named "Sample climb".
pub const CLIMB_GPX: &[u8] = include_bytes!("../fixtures/climb.gpx");

/// Uploads the sample GPX as `user` and returns the new journey id.
pub async fn upload_climb(app: &Router, cookie: &str, name: &str) -> i64 {
    let response = post_multipart(
        app,
        "/journeys",
        &[
            ("name", None, name.as_bytes()),
            ("gpx", Some("climb.gpx"), CLIMB_GPX),
        ],
        Some(cookie),
    )
    .await;
    assert_eq!(response.status, StatusCode::SEE_OTHER, "{}", response.body);
    response
        .location()
        .strip_prefix("/journeys/")
        .unwrap()
        .parse()
        .unwrap()
}

/// POSTs a JSON body.
pub async fn post_json(
    app: &Router,
    uri: &str,
    json: &serde_json::Value,
    cookie: Option<&str>,
) -> TestResponse {
    let mut request = Request::post(uri).header(header::CONTENT_TYPE, "application/json");
    if let Some(cookie) = cookie {
        request = request.header(header::COOKIE, cookie);
    }
    send(app, request.body(Body::from(json.to_string())).unwrap()).await
}

/// A ride upload: `seconds` samples at `watts` and 90 rpm, covering `distance_m` evenly.
pub fn ride_json(
    id: &str,
    journey_id: Option<i64>,
    seconds: i64,
    watts: i64,
    distance_m: f64,
) -> serde_json::Value {
    let samples: Vec<serde_json::Value> = (1..=seconds)
        .map(|t| {
            let dist = distance_m * t as f64 / seconds as f64;
            serde_json::json!([t, watts, 90.0, 25.0, (dist * 10.0).round() / 10.0, 5.0])
        })
        .collect();
    serde_json::json!({
        "id": id,
        "kind": "sim",
        "journey_id": journey_id,
        "started_at": 1_790_000_000,
        "samples": samples,
    })
}

/// Uploads a ride and returns the response's JSON.
pub async fn upload_ride(
    app: &Router,
    cookie: &str,
    ride: &serde_json::Value,
) -> serde_json::Value {
    let response = post_json(app, "/api/rides", ride, Some(cookie)).await;
    assert!(
        response.status.is_success(),
        "{} {}",
        response.status,
        response.body
    );
    serde_json::from_str(&response.body).unwrap()
}
