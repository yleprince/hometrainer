use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use hometrainer::auth::{invite, unix_now};

mod common;
use common::*;

#[tokio::test]
async fn pages_need_a_login() {
    let app = app().await;
    let response = get(&app, "/", None).await;
    assert_eq!(response.status, StatusCode::SEE_OTHER);
    assert_eq!(response.location(), "/login");

    let htmx = send(
        &app,
        Request::get("/")
            .header("hx-request", "true")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(htmx.status, StatusCode::UNAUTHORIZED);
    assert_eq!(htmx.headers["hx-redirect"], "/login");

    let forged = get(&app, "/", Some("session=deadbeef")).await;
    assert_eq!(forged.status, StatusCode::SEE_OTHER);
}

#[tokio::test]
async fn bootstrap_invite_creates_the_admin() {
    let state = state().await;
    let app = hometrainer::app(state.clone());

    let token = invite::ensure_bootstrap(&state.db).await.unwrap().unwrap();
    assert_eq!(
        invite::ensure_bootstrap(&state.db).await.unwrap(),
        Some(token.clone()),
        "restarts print the same link"
    );

    let page = get(&app, &format!("/invite/{token}"), None).await;
    assert_eq!(page.status, StatusCode::OK);
    assert!(page.body.contains("Create your account"));

    let created = post_form(
        &app,
        &format!("/invite/{token}"),
        "username=Yrieix&password=velo-velo&password_confirm=velo-velo",
        None,
    )
    .await;
    assert_eq!(created.status, StatusCode::SEE_OTHER);
    assert_eq!(created.location(), "/");
    let cookie = created.session_cookie();

    let home = get(&app, "/", Some(&cookie)).await;
    assert_eq!(home.status, StatusCode::OK);
    assert!(home.body.contains("Hi Yrieix"));

    let is_admin: bool = sqlx::query_scalar("SELECT is_admin FROM users WHERE username = 'yrieix'")
        .fetch_one(&state.db)
        .await
        .unwrap();
    assert!(is_admin);

    // One-time link, and no new bootstrap invite once a user exists.
    let reused = get(&app, &format!("/invite/{token}"), None).await;
    assert_eq!(reused.status, StatusCode::NOT_FOUND);
    assert_eq!(invite::ensure_bootstrap(&state.db).await.unwrap(), None);

    // The new account can log in with its password (username ignores case).
    login(&app, "yrieix", "velo-velo").await;
}

#[tokio::test]
async fn signup_validation() {
    let state = state().await;
    let app = hometrainer::app(state.clone());
    let token = invite::ensure_bootstrap(&state.db).await.unwrap().unwrap();
    let uri = format!("/invite/{token}");

    for (form, expected) in [
        (
            "username=ab&password=velo-velo&password_confirm=velo-velo",
            "3 to 32",
        ),
        (
            "username=a+b&password=velo-velo&password_confirm=velo-velo",
            "may only contain",
        ),
        (
            "username=abc&password=short&password_confirm=short",
            "at least 8",
        ),
        (
            "username=abc&password=velo-velo&password_confirm=velo-vela",
            "don&#39;t match",
        ),
    ] {
        let response = post_form(&app, &uri, form, None).await;
        assert_eq!(response.status, StatusCode::UNPROCESSABLE_ENTITY, "{form}");
        assert!(
            response.body.contains(expected),
            "{form}: {}",
            response.body
        );
    }

    create_user(&state, "taken", "velo-velo").await;
    let taken = post_form(
        &app,
        &uri,
        "username=TAKEN&password=velo-velo&password_confirm=velo-velo",
        None,
    )
    .await;
    assert_eq!(taken.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(taken.body.contains("already taken"));
    assert!(
        invite::is_valid(&state.db, &token).await.unwrap(),
        "invite not consumed"
    );

    let unknown = post_form(
        &app,
        "/invite/nope",
        "username=abc&password=velo-velo&password_confirm=velo-velo",
        None,
    )
    .await;
    assert_eq!(unknown.status, StatusCode::NOT_FOUND);

    sqlx::query("UPDATE invites SET expires_at = ?")
        .bind(unix_now() - 1)
        .execute(&state.db)
        .await
        .unwrap();
    assert_eq!(get(&app, &uri, None).await.status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn login_and_logout() {
    let state = state().await;
    let app = hometrainer::app(state.clone());
    create_user(&state, "alice", "velo-velo").await;

    let wrong = post_form(&app, "/login", "username=alice&password=nope-nope", None).await;
    assert_eq!(wrong.status, StatusCode::UNAUTHORIZED);
    assert!(wrong.body.contains("Wrong username or password"));
    let unknown = post_form(&app, "/login", "username=bob&password=velo-velo", None).await;
    assert_eq!(unknown.status, StatusCode::UNAUTHORIZED);
    assert!(unknown.body.contains("Wrong username or password"));

    let ok = post_form(&app, "/login", "username=alice&password=velo-velo", None).await;
    assert_eq!(ok.status, StatusCode::SEE_OTHER);
    let set_cookie = ok.headers[header::SET_COOKIE].to_str().unwrap().to_owned();
    assert!(set_cookie.contains("HttpOnly"));
    assert!(set_cookie.contains("SameSite=Lax"));
    assert!(!set_cookie.contains("Secure"), "BASE_URL is http in tests");
    let cookie = ok.session_cookie();

    assert_eq!(get(&app, "/", Some(&cookie)).await.status, StatusCode::OK);
    let login_page = get(&app, "/login", Some(&cookie)).await;
    assert_eq!(
        login_page.status,
        StatusCode::SEE_OTHER,
        "already logged in"
    );

    let out = post_form(&app, "/logout", "", Some(&cookie)).await;
    assert_eq!(out.status, StatusCode::SEE_OTHER);
    assert_eq!(out.location(), "/login");
    assert!(
        out.headers[header::SET_COOKIE]
            .to_str()
            .unwrap()
            .starts_with("session=;")
    );
    assert_eq!(
        get(&app, "/", Some(&cookie)).await.status,
        StatusCode::SEE_OTHER
    );
}

#[tokio::test]
async fn sessions_expire_and_slide() {
    let state = state().await;
    let app = hometrainer::app(state.clone());
    create_user(&state, "alice", "velo-velo").await;
    let cookie = login(&app, "alice", "velo-velo").await;

    // Close to expiry: a request renews it for 30 days.
    sqlx::query("UPDATE sessions SET expires_at = ?")
        .bind(unix_now() + 3600)
        .execute(&state.db)
        .await
        .unwrap();
    assert_eq!(get(&app, "/", Some(&cookie)).await.status, StatusCode::OK);
    let expires_at: i64 = sqlx::query_scalar("SELECT expires_at FROM sessions")
        .fetch_one(&state.db)
        .await
        .unwrap();
    assert!(expires_at > unix_now() + 29 * 24 * 3600);

    sqlx::query("UPDATE sessions SET expires_at = ?")
        .bind(unix_now() - 1)
        .execute(&state.db)
        .await
        .unwrap();
    assert_eq!(
        get(&app, "/", Some(&cookie)).await.status,
        StatusCode::SEE_OTHER
    );
}

async fn login_from(app: &axum::Router, ip: &str, form: &str) -> StatusCode {
    let request = Request::post("/login")
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .header("x-forwarded-for", ip)
        .body(Body::from(form.to_owned()))
        .unwrap();
    send(app, request).await.status
}

#[tokio::test]
async fn failed_logins_are_rate_limited() {
    let state = state().await;
    let app = hometrainer::app(state.clone());
    create_user(&state, "alice", "velo-velo").await;
    create_user(&state, "bob", "velo-velo").await;

    // 10 failures from one IP against different usernames: the IP is blocked...
    for i in 0..10 {
        let form = format!("username=nobody{i}&password=wrong-wrong");
        assert_eq!(
            login_from(&app, "9.9.9.9", &form).await,
            StatusCode::UNAUTHORIZED
        );
    }
    let blocked = login_from(&app, "9.9.9.9", "username=alice&password=velo-velo").await;
    assert_eq!(
        blocked,
        StatusCode::TOO_MANY_REQUESTS,
        "even with the right password"
    );
    // ...but other clients can still log in.
    let other = login_from(&app, "8.8.8.8", "username=alice&password=velo-velo").await;
    assert_eq!(other, StatusCode::SEE_OTHER);

    // 10 failures against one username from many IPs: the username is blocked.
    for i in 0..10 {
        let ip = format!("7.7.7.{i}");
        assert_eq!(
            login_from(&app, &ip, "username=BOB&password=wrong-wrong").await,
            StatusCode::UNAUTHORIZED
        );
    }
    let bob = login_from(&app, "6.6.6.6", "username=bob&password=velo-velo").await;
    assert_eq!(bob, StatusCode::TOO_MANY_REQUESTS);
}
