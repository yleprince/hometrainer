//! Accounts: invite-only signup, password login, cookie sessions.

pub mod invite;
pub mod password;
pub mod rate_limit;
pub mod routes;
pub mod session;

use std::convert::Infallible;
use std::net::SocketAddr;

use axum::extract::{ConnectInfo, FromRequestParts, OptionalFromRequestParts};
use axum::http::request::Parts;
use axum::http::{HeaderValue, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};

use crate::AppState;
use crate::render::internal_error;

/// The logged-in user. Use it as a handler argument to require a login: without a valid
/// session the request is redirected to `/login` (htmx requests get an `HX-Redirect`, and
/// `/api/` requests a bare 401, since `fetch` would follow a redirect to the login page).
#[derive(Debug, Clone)]
pub struct CurrentUser {
    pub id: i64,
    pub username: String,
    pub is_admin: bool,
}

impl FromRequestParts<AppState> for CurrentUser {
    type Rejection = Response;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, Response> {
        match session::user_from_headers(&state.db, &parts.headers).await {
            Ok(Some(user)) => Ok(user),
            Ok(None) if parts.uri.path().starts_with("/api/") => {
                Err((StatusCode::UNAUTHORIZED, "login required").into_response())
            }
            Ok(None) if parts.headers.contains_key("hx-request") => {
                let mut response = StatusCode::UNAUTHORIZED.into_response();
                response
                    .headers_mut()
                    .insert("hx-redirect", HeaderValue::from_static("/login"));
                Err(response)
            }
            Ok(None) => Err(Redirect::to("/login").into_response()),
            Err(err) => Err(internal_error(err)),
        }
    }
}

impl OptionalFromRequestParts<AppState> for CurrentUser {
    type Rejection = Response;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Option<Self>, Response> {
        session::user_from_headers(&state.db, &parts.headers)
            .await
            .map_err(internal_error)
    }
}

/// The client's IP address, used as a rate-limit key. Behind Nginx Proxy Manager it is the
/// last `X-Forwarded-For` entry (the one the proxy appended), otherwise the TCP peer.
pub struct ClientIp(pub String);

impl<S: Send + Sync> FromRequestParts<S> for ClientIp {
    type Rejection = Infallible;

    async fn from_request_parts(parts: &mut Parts, _: &S) -> Result<Self, Infallible> {
        let peer = parts
            .extensions
            .get::<ConnectInfo<SocketAddr>>()
            .map(|ConnectInfo(addr)| addr.ip().to_string());
        let forwarded = parts
            .headers
            .get("x-forwarded-for")
            .and_then(|v| v.to_str().ok());
        Ok(Self(client_ip(forwarded, peer)))
    }
}

fn client_ip(forwarded_for: Option<&str>, peer: Option<String>) -> String {
    forwarded_for
        .and_then(|list| list.rsplit(',').map(str::trim).find(|s| !s.is_empty()))
        .map(str::to_owned)
        .or(peer)
        .unwrap_or_else(|| "unknown".to_owned())
}

/// Usernames: 3 to 32 characters among letters, digits, `.`, `_` and `-`.
pub fn validate_username(username: &str) -> Result<(), &'static str> {
    let len = username.chars().count();
    if !(3..=32).contains(&len) {
        return Err("Username must be 3 to 32 characters long.");
    }
    if !username
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
    {
        return Err("Username may only contain letters, digits, '.', '_' and '-'.");
    }
    Ok(())
}

pub const MIN_PASSWORD_LEN: usize = 8;
const MAX_PASSWORD_LEN: usize = 128;

pub fn validate_password(password: &str) -> Result<(), &'static str> {
    let len = password.chars().count();
    if len < MIN_PASSWORD_LEN {
        return Err("Password must be at least 8 characters long.");
    }
    if len > MAX_PASSWORD_LEN {
        return Err("Password must be at most 128 characters long.");
    }
    Ok(())
}

/// 256 random bits, hex encoded: session and invite tokens.
pub fn random_token() -> String {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).expect("system random number generator");
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Current time in Unix seconds.
pub fn unix_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("system clock after 1970")
        .as_secs() as i64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn client_ip_prefers_last_forwarded_entry() {
        let peer = Some("10.0.0.2".to_owned());
        assert_eq!(client_ip(Some("1.1.1.1, 2.2.2.2"), peer.clone()), "2.2.2.2");
        assert_eq!(client_ip(Some("3.3.3.3"), None), "3.3.3.3");
        assert_eq!(client_ip(Some(" , "), peer.clone()), "10.0.0.2");
        assert_eq!(client_ip(None, peer), "10.0.0.2");
        assert_eq!(client_ip(None, None), "unknown");
    }

    #[test]
    fn usernames() {
        assert!(validate_username("yrieix").is_ok());
        assert!(validate_username("a.b_c-9").is_ok());
        assert!(validate_username("ab").is_err());
        assert!(validate_username(&"a".repeat(33)).is_err());
        assert!(validate_username("with space").is_err());
        assert!(validate_username("émile").is_err());
    }

    #[test]
    fn passwords() {
        assert!(validate_password("12345678").is_ok());
        assert!(validate_password("1234567").is_err());
        assert!(validate_password(&"x".repeat(129)).is_err());
    }

    #[test]
    fn tokens_are_random_hex() {
        let (a, b) = (random_token(), random_token());
        assert_eq!(a.len(), 64);
        assert!(a.chars().all(|c| c.is_ascii_hexdigit()));
        assert_ne!(a, b);
    }
}
