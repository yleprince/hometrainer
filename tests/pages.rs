use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use http_body_util::BodyExt;
use tower::ServiceExt;

mod common;

#[tokio::test]
async fn login_page_renders_the_base_layout() {
    let response = common::app()
        .await
        .oneshot(Request::get("/login").body(Body::empty()).unwrap())
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::OK);
    assert!(
        response.headers()[header::CONTENT_TYPE]
            .to_str()
            .unwrap()
            .starts_with("text/html")
    );
    let body = response.into_body().collect().await.unwrap().to_bytes();
    let html = std::str::from_utf8(&body).unwrap();
    assert!(html.contains(r#"href="/static/css/app.css""#));
    assert!(html.contains(r#"src="/static/vendor/htmx.min.js""#));
}

#[tokio::test]
async fn serves_vendored_htmx() {
    let response = common::app()
        .await
        .oneshot(
            Request::get("/static/vendor/htmx.min.js")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::OK);
}

#[tokio::test]
async fn trainer_check_page_loads_the_ble_module() {
    let state = common::state().await;
    let app = hometrainer::app(state.clone());
    common::create_user(&state, "alice", "velo-velo").await;
    let cookie = common::login(&app, "alice", "velo-velo").await;

    let page = common::get(&app, "/trainer", Some(&cookie)).await;
    assert_eq!(page.status, StatusCode::OK);
    assert!(page.body.contains(r#"src="/static/js/pages/trainer.js""#));
    for module in ["/static/js/pages/trainer.js", "/static/js/ble/ftms.js"] {
        assert_eq!(
            common::get(&app, module, None).await.status,
            StatusCode::OK,
            "{module}"
        );
    }
    assert_eq!(
        common::get(&app, "/trainer", None).await.status,
        StatusCode::SEE_OTHER
    );
}

#[tokio::test]
async fn the_app_is_installable() {
    let app = common::app().await;
    let login = common::get(&app, "/login", None).await;
    assert!(
        login
            .body
            .contains(r#"<link rel="manifest" href="/static/manifest.webmanifest">"#)
    );
    assert!(login.body.contains(r#"name="theme-color""#));

    let manifest = common::get(&app, "/static/manifest.webmanifest", None).await;
    assert_eq!(manifest.status, StatusCode::OK);
    assert_eq!(
        manifest.headers[header::CONTENT_TYPE],
        "application/manifest+json"
    );
    let json: serde_json::Value = serde_json::from_str(&manifest.body).unwrap();
    assert_eq!(json["start_url"], "/");
    assert_eq!(json["scope"], "/");
    assert_eq!(json["display"], "standalone");
    let icons = json["icons"].as_array().unwrap();
    for size in ["192x192", "512x512"] {
        assert!(
            icons
                .iter()
                .any(|i| i["sizes"] == size && i["purpose"] == "any"),
            "{size}"
        );
    }
    assert!(icons.iter().any(|i| i["purpose"] == "maskable"));
    for icon in icons {
        let src = icon["src"].as_str().unwrap();
        let response = app
            .clone()
            .oneshot(Request::get(src).body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK, "{src}");
    }
}
