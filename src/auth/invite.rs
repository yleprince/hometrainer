//! One-time signup links. Accounts can only be created through one.

use sqlx::SqlitePool;

use super::{random_token, unix_now};

/// How long an invite link stays valid.
pub const INVITE_TTL_SECS: i64 = 7 * 24 * 3600;

/// Whether `token` is an unused, unexpired invite.
pub async fn is_valid(db: &SqlitePool, token: &str) -> Result<bool, sqlx::Error> {
    let found: Option<i64> = sqlx::query_scalar(
        "SELECT 1 FROM invites WHERE token = ? AND used_at IS NULL AND expires_at > ?",
    )
    .bind(token)
    .bind(unix_now())
    .fetch_optional(db)
    .await?;
    Ok(found.is_some())
}

/// While there is no user, makes sure a valid bootstrap invite exists (reusing the current one)
/// and returns its token, so the first start can print an admin signup link.
pub async fn ensure_bootstrap(db: &SqlitePool) -> Result<Option<String>, sqlx::Error> {
    let users: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM users")
        .fetch_one(db)
        .await?;
    if users > 0 {
        return Ok(None);
    }
    let now = unix_now();
    let existing: Option<String> = sqlx::query_scalar(
        "SELECT token FROM invites
         WHERE created_by IS NULL AND used_at IS NULL AND expires_at > ?
         ORDER BY expires_at DESC LIMIT 1",
    )
    .bind(now)
    .fetch_optional(db)
    .await?;
    if let Some(token) = existing {
        return Ok(Some(token));
    }
    let token = random_token();
    sqlx::query("INSERT INTO invites (token, created_by, expires_at) VALUES (?, NULL, ?)")
        .bind(&token)
        .bind(now + INVITE_TTL_SECS)
        .execute(db)
        .await?;
    Ok(Some(token))
}

pub enum SignupError {
    /// The invite is unknown, used or expired.
    InvalidInvite,
    UsernameTaken,
    Db(sqlx::Error),
}

impl From<sqlx::Error> for SignupError {
    fn from(err: sqlx::Error) -> Self {
        Self::Db(err)
    }
}

/// Uses the invite `token` to create an account, atomically. Bootstrap invites (no creator)
/// make an admin. Returns the new user's id.
pub async fn redeem(
    db: &SqlitePool,
    token: &str,
    username: &str,
    pw_hash: &str,
) -> Result<i64, SignupError> {
    let now = unix_now();
    let mut tx = db.begin().await?;

    let invite: Option<(Option<i64>,)> = sqlx::query_as(
        "SELECT created_by FROM invites WHERE token = ? AND used_at IS NULL AND expires_at > ?",
    )
    .bind(token)
    .bind(now)
    .fetch_optional(&mut *tx)
    .await?;
    let Some((created_by,)) = invite else {
        return Err(SignupError::InvalidInvite);
    };

    let inserted = sqlx::query_scalar(
        "INSERT INTO users (username, pw_hash, is_admin) VALUES (?, ?, ?) RETURNING id",
    )
    .bind(username)
    .bind(pw_hash)
    .bind(created_by.is_none())
    .fetch_one(&mut *tx)
    .await;
    let user_id: i64 = match inserted {
        Ok(id) => id,
        Err(sqlx::Error::Database(e)) if e.is_unique_violation() => {
            return Err(SignupError::UsernameTaken);
        }
        Err(e) => return Err(e.into()),
    };

    let used = sqlx::query(
        "UPDATE invites SET used_by = ?, used_at = ? WHERE token = ? AND used_at IS NULL",
    )
    .bind(user_id)
    .bind(now)
    .bind(token)
    .execute(&mut *tx)
    .await?;
    if used.rows_affected() != 1 {
        return Err(SignupError::InvalidInvite);
    }

    tx.commit().await?;
    Ok(user_id)
}
