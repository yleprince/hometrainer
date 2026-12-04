use axum::http::StatusCode;
use sqlx::Row;

mod common;
use common::*;

const RIDE_1: &str = "6f1d2a3b-4c5d-4e6f-8a9b-0c1d2e3f4a5b";
const RIDE_2: &str = "7a2e3b4c-5d6e-4f70-9b0c-1d2e3f4a5b6c";

async fn position(app: &axum::Router, cookie: &str, journey: i64) -> f64 {
    let response = get(
        app,
        &format!("/api/journeys/{journey}/position"),
        Some(cookie),
    )
    .await;
    let json: serde_json::Value = serde_json::from_str(&response.body).unwrap();
    json["position_m"].as_f64().unwrap()
}

#[tokio::test]
async fn rides_add_up_along_the_journey() {
    let state = state().await;
    let app = hometrainer::app(state.clone());
    create_user(&state, "alice", "velo-velo").await;
    let cookie = login(&app, "alice", "velo-velo").await;
    post_form(
        &app,
        "/settings",
        "weight_kg=70&bike_weight_kg=8&ftp_w=200&sim_difficulty=50",
        Some(&cookie),
    )
    .await;
    let journey = upload_climb(&app, &cookie, "").await;
    assert_eq!(position(&app, &cookie, journey).await, 0.0);

    // 10 min at 200 W covering 600 m of the 1 km climb.
    let first = upload_ride(
        &app,
        &cookie,
        &ride_json(RIDE_1, Some(journey), 600, 200, 600.0),
    )
    .await;
    assert_eq!(first["id"], RIDE_1);
    assert_eq!(first["url"], format!("/rides/{RIDE_1}"));
    assert_eq!(first["created"], true);
    assert_eq!(first["journey_id"], journey);
    assert_eq!(first["start_m"], 0.0);
    assert_eq!(first["end_m"], 600.0);
    assert_eq!(position(&app, &cookie, journey).await, 600.0);

    let row = sqlx::query(
        "SELECT duration_s, moving_s, distance_m, elevation_gain_m, avg_power, np, tss,
                avg_cadence, max_power FROM rides WHERE id = ?",
    )
    .bind(RIDE_1)
    .fetch_one(&state.db)
    .await
    .unwrap();
    let int = |column: &str| row.get::<i64, _>(column);
    let real = |column: &str| row.get::<f64, _>(column);
    assert_eq!(
        (int("duration_s"), int("moving_s"), real("distance_m")),
        (600, 600, 600.0)
    );
    let gain = real("elevation_gain_m");
    assert!(gain > 20.0 && gain < 31.0, "about 5 % of 600 m: {gain}");
    assert_eq!(
        (real("avg_power"), real("np"), real("avg_cadence")),
        (200.0, 200.0, 90.0)
    );
    assert_eq!(int("max_power"), 200);
    let tss = real("tss");
    assert!((tss - 600.0 / 3600.0 * 100.0).abs() < 1e-9, "{tss}");
    let samples: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM ride_samples WHERE ride_id = ?")
        .bind(RIDE_1)
        .fetch_one(&state.db)
        .await
        .unwrap();
    assert_eq!(samples, 600);

    // The next ride starts there, and stops at the end of the journey.
    let second = upload_ride(
        &app,
        &cookie,
        &ride_json(RIDE_2, Some(journey), 120, 250, 900.0),
    )
    .await;
    assert_eq!(second["start_m"], 600.0);
    let total = second["end_m"].as_f64().unwrap();
    assert!((total - 1000.8).abs() < 1.0, "{total}");
    assert_eq!(
        second["distance_m"], 900.0,
        "the ride keeps its own distance"
    );
    assert_eq!(position(&app, &cookie, journey).await, total);
}

#[tokio::test]
async fn uploading_the_same_ride_twice_stores_it_once() {
    let state = state().await;
    let app = hometrainer::app(state.clone());
    create_user(&state, "alice", "velo-velo").await;
    create_user(&state, "bob", "velo-velo").await;
    let alice = login(&app, "alice", "velo-velo").await;
    let bob = login(&app, "bob", "velo-velo").await;
    let journey = upload_climb(&app, &alice, "").await;
    let ride = ride_json(RIDE_1, Some(journey), 60, 150, 300.0);

    let first = post_json(&app, "/api/rides", &ride, Some(&alice)).await;
    assert_eq!(first.status, StatusCode::CREATED);
    let again = post_json(&app, "/api/rides", &ride, Some(&alice)).await;
    assert_eq!(again.status, StatusCode::OK);
    let again: serde_json::Value = serde_json::from_str(&again.body).unwrap();
    assert_eq!(again["created"], false);
    assert_eq!(again["start_m"], 0.0);
    assert_eq!(again["end_m"], 300.0);
    assert_eq!(position(&app, &alice, journey).await, 300.0, "counted once");

    // The id in upper case is the same ride.
    let mut upper = ride.clone();
    upper["id"] = RIDE_1.to_uppercase().into();
    assert_eq!(
        post_json(&app, "/api/rides", &upper, Some(&alice))
            .await
            .status,
        StatusCode::OK
    );
    assert_eq!(
        post_json(&app, "/api/rides", &ride, Some(&bob))
            .await
            .status,
        StatusCode::CONFLICT
    );
}

#[tokio::test]
async fn a_ride_on_someone_elses_journey_counts_for_no_journey() {
    let state = state().await;
    let app = hometrainer::app(state.clone());
    create_user(&state, "alice", "velo-velo").await;
    create_user(&state, "bob", "velo-velo").await;
    let alice = login(&app, "alice", "velo-velo").await;
    let bob = login(&app, "bob", "velo-velo").await;
    let journey = upload_climb(&app, &alice, "").await;

    let ride = upload_ride(
        &app,
        &bob,
        &ride_json(RIDE_1, Some(journey), 60, 150, 300.0),
    )
    .await;
    assert_eq!(ride["journey_id"], serde_json::Value::Null);
    assert_eq!(ride["start_m"], serde_json::Value::Null);
    assert_eq!(position(&app, &alice, journey).await, 0.0);
    let gain: f64 = sqlx::query_scalar("SELECT elevation_gain_m FROM rides WHERE id = ?")
        .bind(RIDE_1)
        .fetch_one(&state.db)
        .await
        .unwrap();
    assert!(
        (gain - 15.0).abs() < 0.1,
        "5 % of 300 m from the grades: {gain}"
    );
}

#[tokio::test]
async fn bad_uploads_are_refused() {
    let state = state().await;
    let app = hometrainer::app(state.clone());
    create_user(&state, "alice", "velo-velo").await;
    let cookie = login(&app, "alice", "velo-velo").await;

    let ride = ride_json(RIDE_1, None, 60, 150, 300.0);
    assert_eq!(
        post_json(&app, "/api/rides", &ride, None).await.status,
        StatusCode::UNAUTHORIZED
    );

    let mut bad = ride.clone();
    bad["samples"][10][4] = serde_json::json!(1.0);
    let response = post_json(&app, "/api/rides", &bad, Some(&cookie)).await;
    assert_eq!(response.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(
        response.body.contains("distance must not decrease"),
        "{}",
        response.body
    );

    let mut bad = ride.clone();
    bad["id"] = "ride-1".into();
    let response = post_json(&app, "/api/rides", &bad, Some(&cookie)).await;
    assert_eq!(response.status, StatusCode::UNPROCESSABLE_ENTITY);

    let mut bad = ride.clone();
    bad["samples"] = serde_json::json!("nope");
    let response = post_json(&app, "/api/rides", &bad, Some(&cookie)).await;
    assert!(response.status.is_client_error());

    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM rides")
        .fetch_one(&state.db)
        .await
        .unwrap();
    assert_eq!(count, 0);
}

#[tokio::test]
async fn history_and_ride_page() {
    let state = state().await;
    let app = hometrainer::app(state.clone());
    create_user(&state, "alice", "velo-velo").await;
    create_user(&state, "bob", "velo-velo").await;
    let alice = login(&app, "alice", "velo-velo").await;
    let bob = login(&app, "bob", "velo-velo").await;

    let empty = get(&app, "/rides", Some(&alice)).await;
    assert_eq!(empty.status, StatusCode::OK);
    assert!(empty.body.contains("No ride yet"));

    let journey = upload_climb(&app, &alice, "Col du Test").await;
    upload_ride(
        &app,
        &alice,
        &ride_json(RIDE_1, Some(journey), 600, 200, 600.0),
    )
    .await;
    upload_ride(&app, &alice, &ride_json(RIDE_2, None, 90, 150, 500.0)).await;

    let list = get(&app, "/rides", Some(&alice)).await;
    assert!(list.body.contains(&format!(r#"href="/rides/{RIDE_1}""#)));
    assert!(list.body.contains(&format!(r#"href="/rides/{RIDE_2}""#)));
    assert!(list.body.contains("Col du Test"));
    assert!(
        list.body.contains("Journey ride"),
        "a ride without a journey"
    );
    assert!(list.body.contains(
        r#"<time datetime="2026-09-21T14:13:20Z" data-local>2026-09-21 14:13 UTC</time>"#
    ));
    assert!(list.body.contains("0.6 km"));
    assert!(list.body.contains("10:00 · 200 W"));

    let page = get(&app, &format!("/rides/{RIDE_1}"), Some(&alice)).await;
    assert_eq!(page.status, StatusCode::OK);
    assert!(page.body.contains(&format!(
        r#"data-samples-url="/api/rides/{RIDE_1}/samples""#
    )));
    assert!(page.body.contains(&format!(
        r#"data-route-url="/api/journeys/{journey}/route" data-start-m="0" data-end-m="600""#
    )));
    assert!(page.body.contains("0.0 → 0.6 km"));
    assert!(page.body.contains(r#"src="/static/vendor/echarts.min.js""#));
    assert!(page.body.contains("Normalized power"));
    assert!(page.body.contains("TSS –"), "no FTP, no TSS");
    let other = get(&app, &format!("/rides/{RIDE_2}"), Some(&alice)).await;
    assert!(!other.body.contains("data-route-url"), "no journey, no map");

    let samples = get(&app, &format!("/api/rides/{RIDE_1}/samples"), Some(&alice)).await;
    assert_eq!(samples.status, StatusCode::OK);
    let json: serde_json::Value = serde_json::from_str(&samples.body).unwrap();
    assert_eq!(json["t"].as_array().unwrap().len(), 600);
    assert_eq!(json["t"][0], 1);
    assert_eq!(json["power"][0], 200);
    assert_eq!(json["cadence"][0], 90.0);
    assert_eq!(json["speed_kmh"][0], 25.0);
    assert_eq!(json["dist_m"][599], 600.0);

    // Someone else's ride doesn't exist for bob.
    assert_eq!(
        get(&app, &format!("/rides/{RIDE_1}"), Some(&bob))
            .await
            .status,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        get(&app, &format!("/api/rides/{RIDE_1}/samples"), Some(&bob))
            .await
            .status,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        get(&app, "/rides", None).await.status,
        StatusCode::SEE_OTHER
    );
    for asset in [
        "/static/vendor/echarts.min.js",
        "/static/js/pages/ride-detail.js",
        "/static/js/local-time.js",
        "/static/js/format.js",
    ] {
        assert_eq!(
            get(&app, asset, None).await.status,
            StatusCode::OK,
            "{asset}"
        );
    }
}

#[tokio::test]
async fn the_journey_shows_each_rides_contribution() {
    let state = state().await;
    let app = hometrainer::app(state.clone());
    create_user(&state, "alice", "velo-velo").await;
    let cookie = login(&app, "alice", "velo-velo").await;
    let journey = upload_climb(&app, &cookie, "Col du Test").await;

    let before = get(&app, &format!("/journeys/{journey}"), Some(&cookie)).await;
    assert!(before.body.contains("No ride yet"));
    assert!(before.body.contains(r#"data-done-m="0""#));
    assert!(before.body.contains("0.0 %"));

    upload_ride(
        &app,
        &cookie,
        &ride_json(RIDE_1, Some(journey), 600, 200, 600.0),
    )
    .await;
    upload_ride(
        &app,
        &cookie,
        &ride_json(RIDE_2, Some(journey), 60, 200, 150.0),
    )
    .await;
    // A ride without a journey doesn't show up.
    upload_ride(
        &app,
        &cookie,
        &ride_json("8b3f4c5d-6e7f-4081-9c1d-2e3f4a5b6c7d", None, 60, 200, 300.0),
    )
    .await;

    let page = get(&app, &format!("/journeys/{journey}"), Some(&cookie)).await;
    assert_eq!(page.status, StatusCode::OK);
    assert!(page.body.contains(r#"data-done-m="750""#));
    assert!(page.body.contains("0.8<span"), "750 m ridden");
    assert!(page.body.contains("74.9 %"));
    assert!(page.body.contains("0.3 km to go"));
    let first = page
        .body
        .find(&format!(r#"data-url="/rides/{RIDE_1}""#))
        .unwrap();
    let second = page
        .body
        .find(&format!(r#"data-url="/rides/{RIDE_2}""#))
        .unwrap();
    assert!(first < second, "in route order");
    assert!(page.body.contains(r#"data-start-m="0" data-end-m="600""#));
    assert!(page.body.contains(r#"data-start-m="600" data-end-m="750""#));
    assert!(page.body.contains("+0.6 km"));
    assert!(page.body.contains("0.6 → 0.8 km"));
    assert_eq!(page.body.matches("data-contribution ").count(), 2);

    let list = get(&app, "/journeys", Some(&cookie)).await;
    assert!(list.body.contains("74.9 % ridden"));
    let home = get(&app, "/", Some(&cookie)).await;
    assert!(home.body.contains("0.8 km · 74.9 %"));

    // Finishing the journey.
    upload_ride(
        &app,
        &cookie,
        &ride_json(
            "9c4a5d6e-7f80-4192-ad2e-3f4a5b6c7d8e",
            Some(journey),
            120,
            200,
            1000.0,
        ),
    )
    .await;
    let done = get(&app, &format!("/journeys/{journey}"), Some(&cookie)).await;
    assert!(done.body.contains("100.0 %"));
    assert!(done.body.contains("Complete"));
}
