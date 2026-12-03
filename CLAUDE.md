# Personal Cycling Training Tool

## Overview
A training tool for a Van Rysel D500 smart trainer, growing into a small multi-user, self-hosted app: ride along a virtual journey (e.g. Paris → Brest) on a Leaflet map, structured ERG workouts, ride history and a personal dashboard. Browser app only (no native app). Explicitly NOT a Zwift clone — no virtual shifting, no Zwift Click/Cog support.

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
- BLE connections drop if the device sleeps or the tab is backgrounded — keep a manual reconnect path, and hold a Screen Wake Lock during rides (re-acquire on `visibilitychange`).

## Explicitly out of scope
- Zwift Click / Cog virtual shifting
- iOS/Safari support (Web Bluetooth unavailable)
- Strava API integration (sharing is a generated PNG via the Web Share API + FIT/TCX download)

## Git
- `master` is the real branch. Keep its history **linear**: rebase or fast-forward only, never merge commits.
- The v1 commit sequence is in [docs/COMMIT_PLAN.md](docs/COMMIT_PLAN.md).

## Status
- Current code: single-file prototype [prototype/index.html](prototype/index.html) — no build step, no dependencies, kept as a BLE debugging tool. It will be rewritten into the v2 app, reusing its FTMS code.
  - ✅ Phase 1: live telemetry (Indoor Bike Data) — confirmed on a real D500.
  - ✅ Phase 2: ERG control (`0x05`) with an adaptive ramp — confirmed on a real D500.
  - 🧪 **Spike 0 (mostly done):** SIM mode. `prototype/index.html` reads the Fitness Machine Feature characteristic (`0x2ACC`) and has a SIM grade input + presets sending `0x11`; also holds a Screen Wake Lock. Real-ride results:
    - ✅ Indoor bike simulation is advertised by the D500.
    - ✅ Screen Wake Lock keeps the Android screen on during a ride.
    - ❓ Not reported yet: does the resistance actually change with the grade buttons? If not, commit 12 uses the fallback in [docs/COMMIT_PLAN.md](docs/COMMIT_PLAN.md).
- Next: v1 per the spec roadmap — Rust skeleton + docker compose + login, GPX journey, SIM ride screen with live avatar, post-ride journey progress.
