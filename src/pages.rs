//! Server-rendered pages.

use askama::Template;
use axum::response::Response;

use crate::render::render;

#[derive(Template)]
#[template(path = "home.html")]
struct Home;

pub async fn home() -> Response {
    render(&Home)
}
