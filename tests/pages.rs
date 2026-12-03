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
