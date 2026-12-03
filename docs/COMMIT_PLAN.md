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

## Later (v2 / v3, not broken down yet)
- **v2 Training:** ERG workouts (builder + library), dashboard charts (heatmap, volume, power curve, CTL/ATL/TSB, zones), FIT/TCX export.
- **v3 Social:** invites for other users, race and team journeys, journey queue, share links, live tracking (SSE), share image, outdoor FIT/GPX import.
- **Later:** BLE heart-rate sensor.
