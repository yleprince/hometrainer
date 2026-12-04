-- Recorded rides. The id is a UUID chosen by the client, so a retried upload is stored
-- once. Summaries are computed at upload; the samples are kept for the charts.

CREATE TABLE rides (
    id                TEXT    PRIMARY KEY,
    user_id           INTEGER NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    kind              TEXT    NOT NULL CHECK (kind IN ('sim', 'erg', 'outdoor')),
    started_at        INTEGER NOT NULL,                     -- Unix seconds
    duration_s        INTEGER NOT NULL,                     -- riding time (pauses excluded)
    moving_s          INTEGER NOT NULL,
    distance_m        REAL    NOT NULL,
    elevation_gain_m  REAL    NOT NULL,
    avg_power         REAL,                                 -- NULL without power data
    np                REAL,                                 -- normalized power
    tss               REAL,                                 -- NULL without an FTP
    avg_cadence       REAL,                                 -- while pedalling
    max_power         INTEGER,
    -- The stretch of the journey this ride covered: start_m..end_m, capped at its end.
    journey_id        INTEGER REFERENCES journeys (id) ON DELETE SET NULL,
    start_m           REAL,
    end_m             REAL,
    workout_id        INTEGER,
    notes             TEXT,
    uploaded_at       INTEGER NOT NULL DEFAULT (unixepoch()),
    CHECK ((start_m IS NULL) = (end_m IS NULL))
) STRICT;

CREATE INDEX rides_user_started ON rides (user_id, started_at);
CREATE INDEX rides_journey ON rides (journey_id, user_id);

-- One row per second of riding.
CREATE TABLE ride_samples (
    ride_id    TEXT    NOT NULL REFERENCES rides (id) ON DELETE CASCADE,
    t          INTEGER NOT NULL,                            -- seconds since the start
    power      INTEGER,                                     -- W
    cadence    REAL,                                        -- rpm
    speed_kmh  REAL    NOT NULL,                            -- virtual speed
    dist_m     REAL    NOT NULL,                            -- covered since the start
    grade      REAL,                                        -- real route grade, %
    hr         INTEGER,                                     -- bpm, for a future HR strap
    PRIMARY KEY (ride_id, t)
) STRICT, WITHOUT ROWID;
