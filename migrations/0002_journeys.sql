-- Journeys: a GPX route processed at upload, ridden over many sessions.

CREATE TABLE journeys (
    id                INTEGER PRIMARY KEY,
    name              TEXT    NOT NULL,
    mode              TEXT    NOT NULL DEFAULT 'solo' CHECK (mode IN ('solo', 'race', 'team')),
    created_by        INTEGER REFERENCES users (id) ON DELETE SET NULL,
    total_m           REAL    NOT NULL,
    elevation_gain_m  REAL    NOT NULL,
    gpx_original      BLOB    NOT NULL,                     -- the uploaded file, as is
    created_at        INTEGER NOT NULL DEFAULT (unixepoch())
) STRICT;

-- The route resampled every 10 m (the last point is the very end).
CREATE TABLE journey_points (
    journey_id    INTEGER NOT NULL REFERENCES journeys (id) ON DELETE CASCADE,
    idx           INTEGER NOT NULL,
    lat           REAL    NOT NULL,
    lon           REAL    NOT NULL,
    ele_smoothed  REAL    NOT NULL,                         -- metres
    cum_m         REAL    NOT NULL,                         -- distance from the start
    grade         REAL    NOT NULL,                         -- percent, smoothed and clamped
    PRIMARY KEY (journey_id, idx)
) STRICT, WITHOUT ROWID;

-- Who rides which journey. A user has at most one active journey; the others wait in
-- their queue (queue_pos) or are done.
CREATE TABLE journey_members (
    journey_id   INTEGER NOT NULL REFERENCES journeys (id) ON DELETE CASCADE,
    user_id      INTEGER NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    queue_pos    INTEGER NOT NULL DEFAULT 0,
    status       TEXT    NOT NULL DEFAULT 'queued' CHECK (status IN ('queued', 'active', 'done')),
    joined_at    INTEGER NOT NULL DEFAULT (unixepoch()),
    finished_at  INTEGER,
    PRIMARY KEY (journey_id, user_id)
) STRICT;

CREATE INDEX journey_members_user_id ON journey_members (user_id);
CREATE UNIQUE INDEX journey_members_one_active ON journey_members (user_id) WHERE status = 'active';
