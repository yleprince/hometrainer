-- Accounts. Times are Unix seconds (UTC).

CREATE TABLE users (
    id              INTEGER PRIMARY KEY,
    username        TEXT    NOT NULL UNIQUE COLLATE NOCASE,
    pw_hash         TEXT    NOT NULL,                      -- argon2id PHC string
    is_admin        INTEGER NOT NULL DEFAULT 0 CHECK (is_admin IN (0, 1)),
    weight_kg       REAL,
    bike_weight_kg  REAL    NOT NULL DEFAULT 9,
    ftp_w           INTEGER,
    sim_difficulty  REAL    NOT NULL DEFAULT 0.5 CHECK (sim_difficulty BETWEEN 0 AND 1),
    created_at      INTEGER NOT NULL DEFAULT (unixepoch())
) STRICT;

-- Login sessions. The cookie holds a random token; only its SHA-256 is stored.
CREATE TABLE sessions (
    token_hash  TEXT    PRIMARY KEY,
    user_id     INTEGER NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    created_at  INTEGER NOT NULL DEFAULT (unixepoch()),
    expires_at  INTEGER NOT NULL
) STRICT;

CREATE INDEX sessions_user_id ON sessions (user_id);

-- One-time signup links. created_by is NULL for the bootstrap admin invite.
CREATE TABLE invites (
    token       TEXT    PRIMARY KEY,
    created_by  INTEGER REFERENCES users (id) ON DELETE SET NULL,
    created_at  INTEGER NOT NULL DEFAULT (unixepoch()),
    expires_at  INTEGER NOT NULL,
    used_by     INTEGER REFERENCES users (id) ON DELETE SET NULL,
    used_at     INTEGER
) STRICT;
