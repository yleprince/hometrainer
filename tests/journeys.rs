use axum::http::{StatusCode, header};

mod common;
use common::*;

async fn statuses(state: &hometrainer::AppState, user_id: i64) -> Vec<(i64, String)> {
    sqlx::query_as(
        "SELECT journey_id, status FROM journey_members WHERE user_id = ? ORDER BY journey_id",
    )
    .bind(user_id)
    .fetch_all(&state.db)
    .await
    .unwrap()
}

#[tokio::test]
async fn upload_then_view_the_journey_and_its_route() {
    let state = state().await;
    let app = hometrainer::app(state.clone());
    let alice = create_user(&state, "alice", "velo-velo").await;
    let cookie = login(&app, "alice", "velo-velo").await;

    let empty = get(&app, "/journeys", Some(&cookie)).await;
    assert_eq!(empty.status, StatusCode::OK);
    assert!(empty.body.contains("No journey yet"));

    let id = upload_climb(&app, &cookie, "").await;
    let (name, total_m, gpx): (String, f64, Vec<u8>) =
        sqlx::query_as("SELECT name, total_m, gpx_original FROM journeys WHERE id = ?")
            .bind(id)
            .fetch_one(&state.db)
            .await
            .unwrap();
    assert_eq!(name, "Sample climb", "named from the GPX");
    assert!((total_m - 1000.8).abs() < 1.0);
    assert_eq!(gpx, CLIMB_GPX, "the original file is kept");
    assert_eq!(statuses(&state, alice).await, [(id, "active".into())]);

    let list = get(&app, "/journeys", Some(&cookie)).await;
    assert!(list.body.contains("Sample climb"));
    assert!(list.body.contains("1.0 km"));
    assert!(list.body.contains("Active"));

    let page = get(&app, &format!("/journeys/{id}"), Some(&cookie)).await;
    assert_eq!(page.status, StatusCode::OK);
    assert!(
        page.body
            .contains(&format!(r#"data-route-url="/api/journeys/{id}/route""#))
    );
    assert!(page.body.contains("/static/vendor/leaflet/leaflet.js"));

    let home = get(&app, "/", Some(&cookie)).await;
    assert!(home.body.contains(&format!(r#"href="/journeys/{id}""#)));

    let api = get(&app, &format!("/api/journeys/{id}/route"), Some(&cookie)).await;
    assert_eq!(api.status, StatusCode::OK);
    assert!(
        api.headers[header::CONTENT_TYPE]
            .to_str()
            .unwrap()
            .starts_with("application/json")
    );
    let json: serde_json::Value = serde_json::from_str(&api.body).unwrap();
    assert_eq!(json["name"], "Sample climb");
    let points = json["points"].as_array().unwrap();
    assert_eq!(points.len(), 102);
    assert_eq!(points[0], serde_json::json!([48.0, -3.0, 100.0, 0.0, 5.0]));
    assert_eq!(points[50][3], 500.0);
    assert_eq!(points[50][4], 5.0);
}

#[tokio::test]
async fn a_second_journey_is_queued_until_activated() {
    let state = state().await;
    let app = hometrainer::app(state.clone());
    let alice = create_user(&state, "alice", "velo-velo").await;
    let cookie = login(&app, "alice", "velo-velo").await;

    let first = upload_climb(&app, &cookie, "First").await;
    let second = upload_climb(&app, &cookie, "Second").await;
    assert_eq!(
        statuses(&state, alice).await,
        [(first, "active".into()), (second, "queued".into())]
    );

    let response = post_form(
        &app,
        &format!("/journeys/{second}/activate"),
        "",
        Some(&cookie),
    )
    .await;
    assert_eq!(response.status, StatusCode::SEE_OTHER);
    assert_eq!(response.location(), format!("/journeys/{second}"));
    assert_eq!(
        statuses(&state, alice).await,
        [(first, "queued".into()), (second, "active".into())]
    );

    // Activating the active journey again changes nothing.
    post_form(
        &app,
        &format!("/journeys/{second}/activate"),
        "",
        Some(&cookie),
    )
    .await;
    assert_eq!(
        statuses(&state, alice).await,
        [(first, "queued".into()), (second, "active".into())]
    );
}

#[tokio::test]
async fn journeys_are_private_to_their_members() {
    let state = state().await;
    let app = hometrainer::app(state.clone());
    create_user(&state, "alice", "velo-velo").await;
    let bob = create_user(&state, "bob", "velo-velo").await;
    let alice_cookie = login(&app, "alice", "velo-velo").await;
    let bob_cookie = login(&app, "bob", "velo-velo").await;
    let id = upload_climb(&app, &alice_cookie, "Alice's").await;

    for uri in [
        format!("/journeys/{id}"),
        format!("/api/journeys/{id}/route"),
    ] {
        assert_eq!(
            get(&app, &uri, Some(&bob_cookie)).await.status,
            StatusCode::NOT_FOUND
        );
    }
    let activate = post_form(
        &app,
        &format!("/journeys/{id}/activate"),
        "",
        Some(&bob_cookie),
    )
    .await;
    assert_eq!(activate.status, StatusCode::NOT_FOUND);
    assert!(statuses(&state, bob).await.is_empty());
    assert!(
        !get(&app, "/journeys", Some(&bob_cookie))
            .await
            .body
            .contains("Alice's")
    );
}

#[tokio::test]
async fn bad_uploads_are_explained() {
    let state = state().await;
    let app = hometrainer::app(state.clone());
    create_user(&state, "alice", "velo-velo").await;
    let cookie = login(&app, "alice", "velo-velo").await;

    let no_ele = br#"<gpx><trk><trkseg>
        <trkpt lat="48" lon="-3"/><trkpt lat="48.01" lon="-3"/></trkseg></trk></gpx>"#;
    let cases: [(&[u8], &str); 3] = [
        (no_ele, "no elevation data"),
        (b"hello", "not a valid GPX file"),
        (b"", "Choose a GPX file"),
    ];
    for (file, message) in cases {
        let response = post_multipart(
            &app,
            "/journeys",
            &[("name", None, b"Kept"), ("gpx", Some("x.gpx"), file)],
            Some(&cookie),
        )
        .await;
        assert_eq!(
            response.status,
            StatusCode::UNPROCESSABLE_ENTITY,
            "{message}"
        );
        assert!(
            response.body.contains(message),
            "{message}: {}",
            response.body
        );
        assert!(
            response.body.contains(r#"value="Kept""#),
            "the name is kept"
        );
    }
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM journeys")
        .fetch_one(&state.db)
        .await
        .unwrap();
    assert_eq!(count, 0);
}

#[tokio::test]
async fn journeys_need_a_login() {
    let app = app().await;
    for uri in ["/journeys", "/journeys/1"] {
        assert_eq!(
            get(&app, uri, None).await.status,
            StatusCode::SEE_OTHER,
            "{uri}"
        );
    }
    // fetch() would follow a redirect to the login page: the API answers 401.
    assert_eq!(
        get(&app, "/api/journeys/1/route", None).await.status,
        StatusCode::UNAUTHORIZED
    );
    let upload = post_multipart(
        &app,
        "/journeys",
        &[("gpx", Some("a.gpx"), CLIMB_GPX)],
        None,
    )
    .await;
    assert_eq!(upload.status, StatusCode::SEE_OTHER);
}
