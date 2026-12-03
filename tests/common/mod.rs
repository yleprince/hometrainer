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
