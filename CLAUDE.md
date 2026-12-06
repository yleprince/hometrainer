# Personal Cycling Training Tool

## Overview
A training tool for a Van Rysel D500 smart trainer, growing into a small multi-user, self-hosted app: ride along a virtual journey (e.g. Paris → Brest) on a Leaflet map, structured ERG workouts, ride history and a personal dashboard. Outdoor rides too: the phone streams its GPS live and the real km move the rider along the journey. Browser app only (no native app). Explicitly NOT a Zwift clone — no Zwift Click/Cog support. On-screen "gears" (a grade offset on the SIM grade, plus an auto-shift to 70 rpm) are the only shifting.

**The full product/technical spec lives in [docs/SPEC.md](docs/SPEC.md) — read it before working on v2 features.** This file holds the constraints and current status.

## Hardware
- Trainer: Van Rysel D500, Bluetooth FTMS (Fitness Machine Service) — open standard, no reverse engineering.
- D500 Fitness Machine Feature (`0x2ACC`), read on the real trainer: **targets** resistance, power, indoor bike simulation, spin down; **data** avg speed, cadence, power. Nothing else is advertised (no distance, no HR, no elapsed time), so distance and time stay computed client-side.
- Heart rate: **deferred.** The user's Garmin Instinct 2 likely broadcasts HR over ANT+ only (browsers can't read ANT+). Keep a nullable `hr` column so a standard BLE HR strap (service `0x180D`) can be added later.

## Architecture (target, see spec)
- **Clients:** Android phone and laptop, both full riders, in Chrome/Edge (Web Bluetooth). Mobile first. No iOS/Safari.
- **Backend:** Rust (axum, sqlx/SQLite, askama templates, argon2, cookie sessions). Server-rendered pages + htmx; JSON only where JS needs it (ride upload, live position, chart data). Live tracking over SSE.
- **Frontend:** Tailwind v4 standalone CLI + daisyUI 5 compiled in the Docker build. **No Node/npm.** Plain ES modules for BLE / ride / map; Leaflet + OSM tiles; ECharts for dashboards.
- **Deploy:** `docker-compose.yml` on the Ubuntu server (app + nightly SQLite backup container). Public internet through Nginx Proxy Manager **running on another host** (HTTPS terminated there; SSE needs `proxy_buffering off;`).
- **Accounts:** multi-user via admin invite links only (no open signup). Login rate limited (public server).

## Key technical constraints
- Web Bluetooth requires HTTPS (or `localhost`) and pairing must be triggered by a real user click — no auto-connect on page load.
- FTMS Control Point requires a "request control" handshake. Confirmed on the D500: Request Control (`0x00`) then Start/Resume (`0x07`) is required before Set Target Power (`0x05`) is accepted — done once per connection in `acquireControl()`.
- Control Point commands must be sent one at a time — write, then wait for the matching `0x80` response indication (or timeout), before sending the next op code.
- SIM mode = Set Indoor Bike Simulation Parameters (`0x11`: wind sint16 0.001 m/s, grade sint16 0.01 %, Crr uint8 0.0001, Cw uint8 0.01 kg/m). SIM and ERG are mutually exclusive on the trainer: stop any ERG ramp before sending SIM.
- Outdoor live (spec §7): the server is the source of truth for distance/speed, computed from raw fixes. Android Chrome only delivers `watchPosition` fixes while the screen is on and the tab visible (no background geolocation on the web), so the outdoor page holds the wake lock too. Fixes go to IndexedDB first and leave the queue only when the server acks their `seq`. Real GPS coordinates are owner-only; anything shared shows the virtual journey position.
- BLE connections drop if the device sleeps or the tab is backgrounded — keep a manual reconnect path, and hold a Screen Wake Lock during rides (re-acquire on `visibilitychange`).

## Explicitly out of scope
- Zwift Click / Cog virtual shifting
- iOS/Safari support (Web Bluetooth unavailable)
- Strava API integration (sharing is a generated PNG via the Web Share API + FIT/TCX download)

## Git
- `master` is the real branch. Keep its history **linear**: rebase or fast-forward only, never merge commits.
- The v1 commit sequence is in [docs/COMMIT_PLAN.md](docs/COMMIT_PLAN.md).

## Status
- ✅ **v1 done** (all of [docs/COMMIT_PLAN.md](docs/COMMIT_PLAN.md) Part B): Rust app at the repo root — invite signup/login, profile settings, GPX journeys with map + elevation profile, SIM ride page (FTMS ES modules in `static/js/ble/`, physics + route lookup, live avatar), IndexedDB recorder, ride upload, ride history + detail charts, journey progress view, PWA manifest. Deployment, invites and backup restore: [README.md](README.md).
- No admin UI for extra invites yet: insert a row into `invites` from the shell (see README) until v3.
- [prototype/index.html](prototype/index.html) stays as a standalone BLE debugging tool (FTMS telemetry, ERG ramp, SIM grade, feature readout — all confirmed on a real D500).
- Next: v1.5 Avatars, low-poly 3D riders as map sprites ([docs/COMMIT_PLAN.md](docs/COMMIT_PLAN.md) Part C, spec §6). Then v1.6 Outdoor live, GPS rides streamed from the phone (Part D, spec §7; it can go before Part C). Then v2 Training (ERG workouts, dashboard charts, FIT/TCX export) — break it down into a commit plan first, per the "Later" section of COMMIT_PLAN.md.
