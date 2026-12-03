//! Server-rendered pages.

use askama::Template;
use axum::response::Response;

use crate::auth::CurrentUser;
use crate::render::render;

#[derive(Template)]
#[template(path = "home.html")]
struct Home {
    user: CurrentUser,
}

pub async fn home(user: CurrentUser) -> Response {
    render(&Home { user })
}
