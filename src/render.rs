//! Turns askama templates into HTTP responses.

use std::fmt::Display;

use askama::Template;
use axum::http::StatusCode;
use axum::response::{Html, IntoResponse, Response};

/// Renders a template as an HTML response, or a 500 if rendering fails.
pub fn render(template: &impl Template) -> Response {
    match template.render() {
        Ok(html) => Html(html).into_response(),
        Err(err) => internal_error(err),
    }
}

/// Renders a template with a given status code.
pub fn render_status(status: StatusCode, template: &impl Template) -> Response {
    let mut response = render(template);
    if response.status().is_success() {
        *response.status_mut() = status;
    }
    response
}

/// Logs `err` and answers a bare 500 (details stay in the logs).
pub fn internal_error(err: impl Display) -> Response {
    tracing::error!("internal error: {err}");
    (StatusCode::INTERNAL_SERVER_ERROR, "internal error").into_response()
}
