//! Login sessions: a random token in an HttpOnly cookie, its SHA-256 in the `sessions` table.

use axum::http::HeaderMap;
use axum_extra::extract::cookie::{Cookie, CookieJar, SameSite};
use sha2::{Digest, Sha256};
use sqlx::SqlitePool;

use super::{CurrentUser, random_token, unix_now};

pub const COOKIE_NAME: &str = "session";

/// A session lasts this long after its last renewal.
pub const SESSION_TTL_SECS: i64 = 30 * 24 * 3600;
/// Renew a session (sliding expiry) once less than this much time is left.
const RENEW_BELOW_SECS: i64 = 15 * 24 * 3600;
/// Browsers cap cookie lifetimes at 400 days; the database decides when a session really ends.
const COOKIE_MAX_AGE_DAYS: i64 = 400;

fn token_hash(token: &str) -> String {
    let digest = Sha256::digest(token.as_bytes());
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

/// Creates a session for `user_id` and returns the cookie that carries it.
pub async fn create(
    db: &SqlitePool,
    user_id: i64,
    secure: bool,
) -> Result<Cookie<'static>, sqlx::Error> {
    let token = random_token();
    let now = unix_now();
    sqlx::query("DELETE FROM sessions WHERE expires_at <= ?")
        .bind(now)
        .execute(db)
        .await?;
    sqlx::query("INSERT INTO sessions (token_hash, user_id, expires_at) VALUES (?, ?, ?)")
        .bind(token_hash(&token))
        .bind(user_id)
        .bind(now + SESSION_TTL_SECS)
        .execute(db)
        .await?;
    Ok(session_cookie(token, secure))
}

fn session_cookie(token: String, secure: bool) -> Cookie<'static> {
    Cookie::build((COOKIE_NAME, token))
        .path("/")
        .http_only(true)
        .same_site(SameSite::Lax)
        .secure(secure)
        .max_age(cookie::time::Duration::days(COOKIE_MAX_AGE_DAYS))
        .build()
}

/// A cookie that makes the browser forget the session.
pub fn removal_cookie() -> Cookie<'static> {
    Cookie::build((COOKIE_NAME, "")).path("/").build()
}

/// The user whose valid session cookie is in `headers`, renewing the session when it gets old.
pub async fn user_from_headers(
    db: &SqlitePool,
    headers: &HeaderMap,
) -> Result<Option<CurrentUser>, sqlx::Error> {
    let jar = CookieJar::from_headers(headers);
    let Some(token) = jar.get(COOKIE_NAME).map(|c| c.value().to_owned()) else {
        return Ok(None);
    };
    let hash = token_hash(&token);
    let now = unix_now();

    let row: Option<(i64, String, bool, i64)> = sqlx::query_as(
        "SELECT u.id, u.username, u.is_admin, s.expires_at
         FROM sessions s JOIN users u ON u.id = s.user_id
         WHERE s.token_hash = ? AND s.expires_at > ?",
    )
    .bind(&hash)
    .bind(now)
    .fetch_optional(db)
    .await?;
    let Some((id, username, is_admin, expires_at)) = row else {
        return Ok(None);
    };

    if expires_at - now < RENEW_BELOW_SECS {
        sqlx::query("UPDATE sessions SET expires_at = ? WHERE token_hash = ?")
            .bind(now + SESSION_TTL_SECS)
            .bind(&hash)
            .execute(db)
            .await?;
    }
    Ok(Some(CurrentUser {
        id,
        username,
        is_admin,
    }))
}

/// Deletes the session whose cookie value is `token` (logout).
pub async fn delete(db: &SqlitePool, token: &str) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM sessions WHERE token_hash = ?")
        .bind(token_hash(token))
        .execute(db)
        .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn token_hash_is_hex_sha256() {
        assert_eq!(
            token_hash("abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }
}
