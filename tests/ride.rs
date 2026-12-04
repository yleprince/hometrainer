use axum::http::StatusCode;

mod common;
use common::*;

#[tokio::test]
async fn ride_page_picks_the_active_journey_and_passes_the_profile() {
    let state = state().await;
    let app = hometrainer::app(state.clone());
    create_user(&state, "alice", "velo-velo").await;
    let cookie = login(&app, "alice", "velo-velo").await;
    post_form(
        &app,
        "/settings",
        "weight_kg=72.5&bike_weight_kg=8&ftp_w=&sim_difficulty=40",
        Some(&cookie),
    )
    .await;

    let empty = get(&app, "/ride", Some(&cookie)).await;
    assert_eq!(empty.status, StatusCode::OK);
    assert!(
        empty.body.contains(r#"href="/journeys""#),
        "points to the upload"
    );
    assert!(!empty.body.contains("data-connect"));

    let first = upload_climb(&app, &cookie, "First").await;
    let second = upload_climb(&app, &cookie, "Second").await;
    let page = get(&app, "/ride", Some(&cookie)).await;
    assert_eq!(page.status, StatusCode::OK);
    assert!(
        page.body
            .contains(r#"data-rider-kg="72.5" data-bike-kg="8" data-difficulty="0.4""#)
    );
    assert!(page.body.contains(r#"data-initials="AL""#));
    assert!(page.body.contains(r#"data-user-id=""#));
    for module in [
        "/static/js/pages/ride.js",
        "/static/js/ride/recorder.js",
        "/static/js/ride/store.js",
    ] {
        assert_eq!(
            get(&app, module, None).await.status,
            StatusCode::OK,
            "{module}"
        );
    }
    assert!(
        page.body
            .contains(&format!(r#"<option value="{first}" selected>First"#))
    );
    assert!(
        page.body
            .contains(&format!(r#"<option value="{second}" >Second"#))
    );
    assert!(page.body.contains(r#"src="/static/js/pages/ride.js""#));

    let chosen = get(&app, &format!("/ride?journey={second}"), Some(&cookie)).await;
    assert!(
        chosen
            .body
            .contains(&format!(r#"<option value="{second}" selected>Second"#))
    );
    // Someone else's (or no) journey falls back to the active one.
    let unknown = get(&app, "/ride?journey=999", Some(&cookie)).await;
    assert!(
        unknown
            .body
            .contains(&format!(r#"<option value="{first}" selected>First"#))
    );
}

#[tokio::test]
async fn a_missing_weight_is_left_to_the_page() {
    let state = state().await;
    let app = hometrainer::app(state.clone());
    create_user(&state, "bob", "velo-velo").await;
    let cookie = login(&app, "bob", "velo-velo").await;
    upload_climb(&app, &cookie, "").await;
    let page = get(&app, "/ride", Some(&cookie)).await;
    assert!(
        page.body
            .contains(r#"data-rider-kg="" data-bike-kg="9" data-difficulty="0.5""#)
    );
}

#[tokio::test]
async fn rides_start_at_the_beginning_for_now() {
    let state = state().await;
    let app = hometrainer::app(state.clone());
    create_user(&state, "alice", "velo-velo").await;
    create_user(&state, "bob", "velo-velo").await;
    let alice = login(&app, "alice", "velo-velo").await;
    let bob = login(&app, "bob", "velo-velo").await;
    let id = upload_climb(&app, &alice, "").await;

    let uri = format!("/api/journeys/{id}/position");
    let response = get(&app, &uri, Some(&alice)).await;
    assert_eq!(response.status, StatusCode::OK);
    let json: serde_json::Value = serde_json::from_str(&response.body).unwrap();
    assert_eq!(json["journey_id"], id);
    assert_eq!(json["position_m"], 0.0);
    assert!((json["total_m"].as_f64().unwrap() - 1000.8).abs() < 1.0);

    assert_eq!(
        get(&app, &uri, Some(&bob)).await.status,
        StatusCode::NOT_FOUND
    );
    assert_eq!(get(&app, &uri, None).await.status, StatusCode::SEE_OTHER);
    assert_eq!(get(&app, "/ride", None).await.status, StatusCode::SEE_OTHER);
}
