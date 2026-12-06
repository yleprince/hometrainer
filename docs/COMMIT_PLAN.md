# Commit Plan — v1 (Journey + live map)

Companion to [SPEC.md](SPEC.md). Rules for every v1 commit:
- it builds and passes `cargo test` and `cargo clippy`;
- it leaves something you can try.

**Branch:** `master` is the real branch. History stays **linear**: commits go straight onto `master`, or a short feature branch is rebased and fast-forwarded into it. No merge commits.

## Part A — Current working tree

| # | Commit | Files |
|---|---|---|
| A1 | `docs: add v2 product & technical spec` | `docs/SPEC.md` |
| A2 | `spike: FTMS SIM mode (0x11), feature readout, screen wake lock` | `index.html` |
| A3 | `docs: point CLAUDE.md at the v2 spec` | `CLAUDE.md` |
| A4 | *(after the ride test)* `docs: record D500 SIM mode findings` | `CLAUDE.md`, `docs/SPEC.md` |

## Part B — v1

Layout: the Rust project sits at the repo root (`Cargo.toml`, `src/`, `migrations/`, `templates/`, `static/`, `styles/`). The prototype moves to `prototype/`.

### Foundation
1. `chore: move prototype to prototype/index.html` — kept as a BLE debugging tool.
2. `feat(server): axum skeleton` — config from env (`BIND`, `DATABASE_URL`, `BASE_URL`), tracing, `/healthz`.
3. `build: tailwind v4 standalone + daisyUI 5` — `styles/app.css`, askama base layout, htmx vendored in `static/vendor/`, `justfile` (`just css`, `just dev`) with a script that downloads the Tailwind binary.
4. `build: Dockerfile + docker-compose` — multi-stage build (rust → tailwind → slim runtime), `app` and `backup` services, `./data` and `./backups` volumes, healthcheck.
5. `feat(db): sqlite + migrations` — WAL mode, foreign keys, `users`, `sessions`, `invites`.
6. `feat(auth): invite signup, login, sessions` — argon2, session cookie, auth middleware, login rate limit; the first start prints an admin invite to the logs.
7. `feat(settings): profile page` — weight, bike weight, FTP, sim difficulty.

### Journeys
8. `feat(route): GPX processing` — self-contained module: resample every 10 m, smooth elevation, compute and clamp grade. Unit tests on a small sample GPX. Reject GPX files without elevation.
9. `feat(journeys): tables + upload + map page` — `journeys`, `journey_points`, `journey_members`; Leaflet route + elevation profile; set the active journey.

### Ride screen
10. `feat(ble): port FTMS to ES modules` — `static/js/ble/ftms.js` (command queue, ERG ramp, SIM, features, wake lock) moved over from the prototype with no behaviour change.
11. `feat(ride): physics + route lookup` — `physics.js` (speed from power and grade, changing smoothly) and `route.js` (position → lat/lon/grade). Tests with `node --test` (developer-only tool, no `package.json`).
12. `feat(ride): ride page` — full-screen map with metric cards on top, journey picker, start position from the API, grade × difficulty sent to the trainer (only on a ≥0.2 % change or every 5 s), moving avatar.
13. `feat(ride): IndexedDB recorder` — 1 Hz samples, pause/resume, recovering an unfinished ride after a reload.

### After the ride
14. `feat(api): ride upload` — `rides` + `ride_samples` tables. The ride ID comes from the client, so uploading the same ride twice does nothing. Server computes distance, elevation, avg power, NP, and the ride's start/end on the route (capped at the journey's end).
15. `feat(rides): history + ride detail` — stats, ECharts power/cadence/speed charts, route segment covered.
16. `feat(journeys): progress view` — each ride's contribution as a coloured segment, km and %, contribution list.

### Finish
17. `feat: PWA manifest + icons` — installable on Android.
18. `docs: deployment README + CLAUDE.md status` — Nginx Proxy Manager setup (websockets, `proxy_buffering off;`), invite flow, restoring a backup.

## Fallback
If the D500 rejects simulation mode (`0x11`), commit 12 sends ERG or free-ride targets instead of grades. The rest of the plan is unchanged.

## Part C: v1.5 Avatars

See [SPEC.md §6](SPEC.md#6-avatars). Same rules as Part B: each commit builds, passes `cargo test` / `cargo clippy` (and `node --test` for the JS modules it touches), and leaves something you can try.

1. `docs: avatar spec + commit plan`: `docs/SPEC.md` §6, this part.
2. `feat(db): avatar columns + palette`: migration `0004`: `users.avatar_kind`, `users.avatar_color` (CHECK against the known keys), `avatar_sheets`. `src/avatar.rs`: the character list and the palette (`key → hex, content hex`), with a test that every pair has a text contrast of at least 4.5:1.
3. `feat(theme): the user's colour drives the UI`: `base.html` sets `--color-primary` / `--color-primary-content` from the logged-in user; the route line goes neutral and the ridden part uses the user's colour (`map.js`).
4. `build: vendor three.js`: pinned `three.module.min.js` in `static/vendor/`, loaded through an import map on the pages that need it.
5. `feat(avatar): rig + five riders`: `static/js/avatar/rig.js` (bike, two-bone IK for legs and arms, pedal cycle) and `characters.js` (rouleur, ours, bolt, manchot, grimpeur), `AVATAR_MODEL_VERSION`. `prototype/avatars.html`: the gallery, now using these modules, for tuning. `node --test` on the IK maths.
6. `feat(avatar): poses`: standing (out of the saddle, bike rocking), tuck, freewheel, stopped (foot down, lean) in the rig; `pose.js`: a pure pose picker with hysteresis (thresholds in the spec) and tests.
7. `feat(avatar): sprite sheet bake + storage`: `bake.js` renders 16 headings × (3 poses × 8 frames + stopped) into a PNG; `PUT /api/avatars/{kind}/{color}/{version}` (auth, PNG magic check, size cap, first write wins) and `GET /avatars/{kind}/{color}/{version}.png` (immutable caching).
8. `feat(settings): avatar picker`: character cards + palette swatches with a live 3D preview; saving bakes and uploads a missing sheet. Signup ends on the picker; a "Pick your rider" banner shows until the user saves one.
9. `feat(ride): sprite rider on the map`: `sprite.js` Leaflet marker (row from the route bearing, frame from the real cadence, pose from `pose.js`), name label while riding, bake-before-start if the sheet is missing, initials dot as the fallback.
10. `feat(journeys): rider on the progress view`: a static frame at the current position, facing along the route.
11. `docs: CLAUDE.md status`.

## Part D: v1.6 Outdoor live

See [SPEC.md §7](SPEC.md#7-outdoor-rides-live-gps). Same rules as Part C. Doesn't depend on Part C: without a sprite sheet the rider is the initials dot.

1. `docs: outdoor live spec + commit plan`: `docs/SPEC.md` §7, this part.
2. `spike: GPS logger`: `prototype/gps.html` logs `watchPosition` fixes (accuracy, Doppler speed, altitude, gaps) with a wake lock, and downloads them as JSON. Ride it once to check: fix rate, accuracy on the road, what happens with the screen locked / the tab switched / no signal, battery use per hour. Record the findings in the spec; the JSON becomes test data for commit 4.
3. `feat(db): outdoor tables`: migration `0005`: `rides.live`, `ride_track`, `outdoor_state`.
4. `feat(outdoor): track processing`: `src/outdoor/track.rs`, a pure function (state + batch → new state + deltas): accuracy / time / jump filters, moving detection, haversine distance, gap bridging, smoothed speed, climb with hysteresis. Unit tests, including a replay of the spike's recording.
5. `feat(api): outdoor live endpoints`: start (idempotent on the UUID, `start_m` from the journey progress), fixes (`seq` dedup, batch cap, per-user rate limit, updates `rides` + `ride_samples`), finish, `GET /api/outdoor/live`; a background task finishes rides idle for 3 h. Indoor upload refuses while an outdoor ride is live.
6. `feat(outdoor): GPS + offline queue`: `static/js/outdoor/gps.js` (`watchPosition` wrapper) and `queue.js` (IndexedDB queue, ordered sends every 5 s, ack by `seq`, backoff). `node --test` on the queue logic with a fake transport.
7. `feat(outdoor): ride page`: `/ride/outdoor`: journey picker, start/resume/finish (long press), full-screen journey map with the rider, metric cards, GPS / offline status chip, local estimate while offline, wake lock, pocket mode. Linked from `/ride` and the home page.
8. `feat(rides): outdoor ride detail`: real track on a second map (owner only), speed chart, *live* badge in the history and on the journey view.
9. `docs: CLAUDE.md status + README` (nothing to change in NPM: plain HTTPS POSTs).

## Later (v2 / v3, not broken down yet)
- **v2 Training:** ERG workouts (builder + library), dashboard charts (heatmap, volume, power curve, CTL/ATL/TSB, zones), FIT/TCX export.
- **v3 Social:** invites for other users, race and team journeys, journey queue, share links, live tracking (SSE, which also streams live outdoor rides, virtual position only), share image, outdoor FIT/GPX import (skips rides already tracked live).
- **Later:** BLE heart-rate sensor.
