//! Login, logout and invite signup pages.

use askama::Template;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Redirect, Response};
use axum::{Form, Router, routing::get, routing::post};
use axum_extra::extract::cookie::CookieJar;
use serde::Deserialize;

use super::invite::{self, SignupError};
use super::{ClientIp, CurrentUser, password, session, validate_password, validate_username};
use crate::AppState;
use crate::render::{internal_error, render, render_status};

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/login", get(login_page).post(login))
        .route("/logout", post(logout))
        .route("/invite/{token}", get(signup_page).post(signup))
}

#[derive(Template)]
#[template(path = "login.html")]
struct LoginPage {
    username: String,
    error: Option<String>,
}

#[derive(Template)]
#[template(path = "signup.html")]
struct SignupPage {
    token: String,
    username: String,
    error: Option<String>,
}

#[derive(Template)]
#[template(path = "message.html")]
struct MessagePage {
    title: &'static str,
    message: &'static str,
}

fn invalid_invite() -> Response {
    render_status(
        StatusCode::NOT_FOUND,
        &MessagePage {
            title: "Invite not valid",
            message: "This invite link is unknown, already used or expired. Ask for a new one.",
        },
    )
}

async fn login_page(user: Option<CurrentUser>) -> Response {
    if user.is_some() {
        return Redirect::to("/").into_response();
    }
    render(&LoginPage {
        username: String::new(),
        error: None,
    })
}

#[derive(Deserialize)]
struct LoginForm {
    username: String,
    password: String,
}

async fn login(
    State(state): State<AppState>,
    ClientIp(ip): ClientIp,
    jar: CookieJar,
    Form(form): Form<LoginForm>,
) -> Response {
    let username = form.username.trim().to_owned();
    let keys = [
        format!("ip:{ip}"),
        format!("user:{}", username.to_lowercase()),
    ];
    let page = |error: String| LoginPage {
        username: username.clone(),
        error: Some(error),
    };

    if let Some(wait) = keys.iter().find_map(|k| state.login_limiter.check(k).err()) {
        let minutes = wait.as_secs().div_ceil(60).max(1);
        return render_status(
            StatusCode::TOO_MANY_REQUESTS,
            &page(format!(
                "Too many failed attempts. Try again in {minutes} min."
            )),
        );
    }

    let row: Option<(i64, String)> =
        match sqlx::query_as("SELECT id, pw_hash FROM users WHERE username = ?")
            .bind(&username)
            .fetch_optional(&state.db)
            .await
        {
            Ok(row) => row,
            Err(err) => return internal_error(err),
        };
    // Unknown usernames are checked against a dummy hash: same cost, same answer.
    let verified = password::verify(form.password, row.as_ref().map(|r| r.1.clone())).await;
    let user_id = match row {
        Some((id, _)) if verified => id,
        _ => {
            for key in &keys {
                state.login_limiter.record_failure(key);
            }
            tracing::warn!(%ip, "failed login");
            return render_status(
                StatusCode::UNAUTHORIZED,
                &page("Wrong username or password.".to_owned()),
            );
        }
    };

    state.login_limiter.reset(&keys[1]);
    match session::create(&state.db, user_id, state.config.secure_cookies()).await {
        Ok(cookie) => (jar.add(cookie), Redirect::to("/")).into_response(),
        Err(err) => internal_error(err),
    }
}

async fn logout(State(state): State<AppState>, jar: CookieJar) -> Response {
    if let Some(cookie) = jar.get(session::COOKIE_NAME)
        && let Err(err) = session::delete(&state.db, cookie.value()).await
    {
        return internal_error(err);
    }
    (
        jar.remove(session::removal_cookie()),
        Redirect::to("/login"),
    )
        .into_response()
}

async fn signup_page(State(state): State<AppState>, Path(token): Path<String>) -> Response {
    match invite::is_valid(&state.db, &token).await {
        Ok(true) => render(&SignupPage {
            token,
            username: String::new(),
            error: None,
        }),
        Ok(false) => invalid_invite(),
        Err(err) => internal_error(err),
    }
}

#[derive(Deserialize)]
struct SignupForm {
    username: String,
    password: String,
    password_confirm: String,
}

async fn signup(
    State(state): State<AppState>,
    Path(token): Path<String>,
    jar: CookieJar,
    Form(form): Form<SignupForm>,
) -> Response {
    let username = form.username.trim().to_owned();
    let form_error = |error: &str| {
        render_status(
            StatusCode::UNPROCESSABLE_ENTITY,
            &SignupPage {
                token: token.clone(),
                username: username.clone(),
                error: Some(error.to_owned()),
            },
        )
    };

    match invite::is_valid(&state.db, &token).await {
        Ok(true) => {}
        Ok(false) => return invalid_invite(),
        Err(err) => return internal_error(err),
    }
    if let Err(msg) = validate_username(&username) {
        return form_error(msg);
    }
    if let Err(msg) = validate_password(&form.password) {
        return form_error(msg);
    }
    if form.password != form.password_confirm {
        return form_error("The two passwords don't match.");
    }

    let pw_hash = password::hash(form.password).await;
    let user_id = match invite::redeem(&state.db, &token, &username, &pw_hash).await {
        Ok(id) => id,
        Err(SignupError::InvalidInvite) => return invalid_invite(),
        Err(SignupError::UsernameTaken) => return form_error("This username is already taken."),
        Err(SignupError::Db(err)) => return internal_error(err),
    };
    tracing::info!(user_id, %username, "account created from invite");

    match session::create(&state.db, user_id, state.config.secure_cookies()).await {
        Ok(cookie) => (jar.add(cookie), Redirect::to("/")).into_response(),
        Err(err) => internal_error(err),
    }
}
