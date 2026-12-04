use hometrainer::db;

#[tokio::test]
async fn file_database_is_created_in_wal_mode_with_foreign_keys() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("nested/dir/app.db");
    let url = format!("sqlite://{}", path.display());

    let pool = db::connect(&url).await.unwrap();
    assert!(path.exists(), "database file and parent dirs are created");

    let mode: String = sqlx::query_scalar("PRAGMA journal_mode")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(mode, "wal");
    let fk: i64 = sqlx::query_scalar("PRAGMA foreign_keys")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(fk, 1);
    pool.close().await;

    // Reopening runs the (already applied) migrations again without error.
    let pool = db::connect(&url).await.unwrap();
    let tables: Vec<String> = sqlx::query_scalar(
        "SELECT name FROM sqlite_master WHERE type = 'table' AND name NOT LIKE '\\_%' ESCAPE '\\' ORDER BY name",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        tables,
        [
            "invites",
            "journey_members",
            "journey_points",
            "journeys",
            "ride_samples",
            "rides",
            "sessions",
            "users"
        ]
    );
}

#[tokio::test]
async fn usernames_are_unique_ignoring_case() {
    let pool = db::connect_in_memory().await.unwrap();
    sqlx::query("INSERT INTO users (username, pw_hash) VALUES ('Yrieix', 'x')")
        .execute(&pool)
        .await
        .unwrap();
    let dup = sqlx::query("INSERT INTO users (username, pw_hash) VALUES ('yrieix', 'x')")
        .execute(&pool)
        .await;
    assert!(dup.is_err());
}

#[tokio::test]
async fn user_defaults_and_session_foreign_key() {
    let pool = db::connect_in_memory().await.unwrap();
    let id: i64 =
        sqlx::query_scalar("INSERT INTO users (username, pw_hash) VALUES ('a', 'x') RETURNING id")
            .fetch_one(&pool)
            .await
            .unwrap();
    let (bike, difficulty, admin): (f64, f64, i64) =
        sqlx::query_as("SELECT bike_weight_kg, sim_difficulty, is_admin FROM users WHERE id = ?")
            .bind(id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!((bike, difficulty, admin), (9.0, 0.5, 0));

    let orphan =
        sqlx::query("INSERT INTO sessions (token_hash, user_id, expires_at) VALUES ('t', 999, 0)")
            .execute(&pool)
            .await;
    assert!(orphan.is_err(), "sessions must reference an existing user");

    sqlx::query("INSERT INTO sessions (token_hash, user_id, expires_at) VALUES ('t', ?, 0)")
        .bind(id)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM users WHERE id = ?")
        .bind(id)
        .execute(&pool)
        .await
        .unwrap();
    let left: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM sessions")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(left, 0, "deleting a user deletes their sessions");
}
