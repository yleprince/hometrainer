use axum::body::Body;
use axum::http::{Request, StatusCode, header};

mod common;
use common::*;

async fn profile(state: &hometrainer::AppState) -> (Option<f64>, f64, Option<i64>, f64) {
    sqlx::query_as("SELECT weight_kg, bike_weight_kg, ftp_w, sim_difficulty FROM users")
        .fetch_one(&state.db)
        .await
        .unwrap()
}

#[tokio::test]
async fn shows_the_defaults_then_saves() {
    let state = state().await;
    let app = hometrainer::app(state.clone());
    create_user(&state, "alice", "velo-velo").await;
    let cookie = login(&app, "alice", "velo-velo").await;

    let page = get(&app, "/settings", Some(&cookie)).await;
    assert_eq!(page.status, StatusCode::OK);
    assert!(page.body.contains(r#"name="bike_weight_kg" type="number""#));
    assert!(page.body.contains(r#"value="9""#), "default bike weight");
    assert!(page.body.contains(r#"value="50""#), "default difficulty");

    let saved = post_form(
        &app,
        "/settings",
        "weight_kg=72.5&bike_weight_kg=8.2&ftp_w=245&sim_difficulty=70",
        Some(&cookie),
    )
    .await;
    assert_eq!(saved.status, StatusCode::OK);
    assert!(saved.body.contains("Saved."));
    assert!(saved.body.contains("<html"), "full page without htmx");
    assert_eq!(profile(&state).await, (Some(72.5), 8.2, Some(245), 0.7));

    // Clearing the optional fields stores NULL.
    post_form(
        &app,
        "/settings",
        "weight_kg=&bike_weight_kg=9&ftp_w=&sim_difficulty=50",
        Some(&cookie),
    )
    .await;
    assert_eq!(profile(&state).await, (None, 9.0, None, 0.5));
}

#[tokio::test]
async fn invalid_values_are_shown_back_and_not_saved() {
    let state = state().await;
    let app = hometrainer::app(state.clone());
    create_user(&state, "alice", "velo-velo").await;
    let cookie = login(&app, "alice", "velo-velo").await;

    let response = post_form(
        &app,
        "/settings",
        "weight_kg=7&bike_weight_kg=9&ftp_w=abc&sim_difficulty=50",
        Some(&cookie),
    )
    .await;
    assert_eq!(response.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(response.body.contains("between 30 and 250 kg"));
    assert!(response.body.contains("between 50 and 700 W"));
    assert!(response.body.contains(r#"value="abc""#), "typed value kept");
    assert!(!response.body.contains("Saved."));
    assert_eq!(profile(&state).await, (None, 9.0, None, 0.5));
}

#[tokio::test]
async fn htmx_gets_only_the_form() {
    let state = state().await;
    let app = hometrainer::app(state.clone());
    create_user(&state, "alice", "velo-velo").await;
    let cookie = login(&app, "alice", "velo-velo").await;

    let request = Request::post("/settings")
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .header(header::COOKIE, &cookie)
        .header("hx-request", "true")
        .body(Body::from(
            "weight_kg=80&bike_weight_kg=9&ftp_w=200&sim_difficulty=40",
        ))
        .unwrap();
    let response = send(&app, request).await;
    assert_eq!(response.status, StatusCode::OK);
    assert!(response.body.trim_start().starts_with("<form"));
    assert!(response.body.contains("Saved."));
    assert!(!response.body.contains("<html"));
}

#[tokio::test]
async fn settings_need_a_login() {
    let app = app().await;
    assert_eq!(
        get(&app, "/settings", None).await.status,
        StatusCode::SEE_OTHER
    );
    let post = post_form(
        &app,
        "/settings",
        "weight_kg=80&bike_weight_kg=9&ftp_w=200&sim_difficulty=40",
        None,
    )
    .await;
    assert_eq!(post.status, StatusCode::SEE_OTHER);
}
