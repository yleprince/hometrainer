# Hometrainer v2 — Product & Technical Spec

Status: draft from the brainstorm of 2026-12-03. Replaces the "LAN only / single user" assumptions in `CLAUDE.md`.

## 1. Product decisions

| Topic | Decision |
|---|---|
| Devices | Android phone **and** laptop, both are full riders (Chrome/Edge, Web Bluetooth). Mobile first. No iOS. |
| Users | Multi-user (household + friends). Accounts are created only through **admin invite links** (one-time token → user picks username + password). No open signup. |
| Exposure | **Public internet**: domain → Nginx Proxy Manager (on **another host**) → this server's published port. HTTPS/Let's Encrypt handled by NPM. |
| Heart rate | **Deferred.** Instinct 2 likely broadcasts ANT+ only (not BLE). Keep a nullable `hr` column so a BLE strap can be added later without migration. |
| Ride modes | **Journey ride** = FTMS SIM mode, the trainer follows the route grade. **Workout ride** = ERG; the avatar still moves along the route via the physics model. Both count toward the journey. |
| Hill feel | Per-user **trainer difficulty** (default 50%) scales the grade sent to the trainer. Virtual speed always uses 100% of the real grade. Grade is smoothed and clamped. |
| Journeys | GPX upload (must contain elevation). Modes: **solo**, **race** (same route, see each other's avatars, leaderboard), **team** (everyone's km move one shared avatar). **Sequential**: a queue of journeys per user, overflow km carry over. |
| What counts | Indoor rides auto-count toward the active journey. **Outdoor rides**: FIT/GPX import, their real km are added (the avatar jumps forward). |
| Live view | Another device or a public share link can watch the avatar move in real time. |
| Sharing | Revocable random-token links for: journey progress page, single ride summary, live tracking. Private by default. |
| Strava | **No API.** A "Share" button generates a PNG (distance, % of journey, mini map) and opens the Android share sheet (Web Share API with files), plus a FIT/TCX download for a manual upload. |
| Workouts | In-app builder (steps: duration + watts or %FTP, ramps, repeats) + built-in library (endurance, sweet spot, VO2max, FTP test). |
| Dashboard | Calendar heatmap (km / time toggle), weekly/monthly volume, power curve and bests with estimated FTP, fitness/fatigue (TSS → CTL/ATL/TSB), time in power zones. |
| Ride layout (phone) | **Full-screen map with metric cards overlaid** (top: W / rpm / km/h; bottom: grade, elevation profile strip, journey %). |
| Existing app | Rewrite. Reuse the FTMS parsing / control-point code from `prototype/index.html`. History starts fresh. |
| Backups | Nightly `sqlite3 .backup` snapshot container, keep the last N copies in a mounted folder. |

## 2. Architecture

```
Android / laptop browser ──HTTPS──► NPM (other host) ──HTTP──► ubuntu:8080 ─► app (axum)
   │ Web Bluetooth                                                             │
   └─ D500 (FTMS)                                                    SQLite (volume ./data)
                                                                     backup container ─► ./backups
```

### Backend: Rust
- **axum** + **tokio**, **sqlx** (SQLite, embedded migrations), **askama** templates, **argon2** password hashes, cookie sessions stored in SQLite.
- Server-rendered pages + **htmx** for interactivity. JSON endpoints only where JS needs them (ride upload, live position, chart data).
- Live tracking: the rider `POST`s its position every ~3 s; viewers subscribe over **SSE** (`text/event-stream`). In-memory broadcast channel per live ride, no extra infrastructure.
- Heavy computations happen **once at upload**: power curve bests, NP, TSS, elevation gain, route segment covered. Results go into summary tables, so dashboards are plain SELECTs.

### Frontend
- **Tailwind v4 standalone CLI + daisyUI 5** compiled in the Docker build. **No Node/npm anywhere.**
- Plain ES modules (no bundler) for the interactive parts:
  - `ble/ftms.js`: connect, Indoor Bike Data parsing, Control Point queue (one command at a time, wait for `0x80`), request control + start/resume, `setTargetPower`, `setSimulation(grade, crr, cw, wind)`.
  - `ride/physics.js`: virtual speed from power (see §4).
  - `ride/route.js`: position → lat/lon/elevation/grade lookup on the processed route.
  - `ride/recorder.js`: 1 Hz samples → IndexedDB, upload at the end, retry on failure.
  - `ride/workout.js`: ERG step scheduler.
- **Leaflet** + OSM tiles for maps. **ECharts** for dashboard charts (it has a built-in calendar heatmap). Live ride sparklines stay on a hand-rolled canvas, as today.
- **Screen Wake Lock API** on the ride screen (Android turns off the screen, then BLE drops).
- PWA manifest so it installs on the phone's home screen.

### Deployment (`docker-compose.yml`)
- `app`: multi-stage build (rust builder → tailwind CLI → `debian:stable-slim` runtime), `ports: "8080:8080"`, volume `./data:/data`.
- `backup`: tiny image with `sqlite3` + cron, nightly `.backup` into `./backups`, keeps the last 14.
- NPM (other host): proxy host → `http://<server-ip>:8080`, websockets on, and in *Advanced* add `proxy_buffering off;` so SSE isn't buffered.
- Bootstrap: on first start, if no users exist, the app prints a one-time **admin invite link** to the logs.
- Login rate limiting (the server is public).

## 3. Data model (SQLite)

```
users(id, username UNIQUE, pw_hash, is_admin, weight_kg, bike_weight_kg DEFAULT 9,
      ftp_w, sim_difficulty DEFAULT 0.5, created_at)
invites(token PK, created_by, expires_at, used_by NULL, used_at NULL)
sessions(token PK, user_id, expires_at)

journeys(id, name, mode CHECK(mode IN ('solo','race','team')), created_by,
         total_m, elevation_gain_m, gpx_original BLOB, created_at)
journey_points(journey_id, idx, lat, lon, ele_smoothed, cum_m, grade)   -- resampled every 10 m
journey_members(journey_id, user_id, queue_pos, status ('queued','active','done'),
                joined_at, finished_at)

rides(id, user_id, kind ('sim','erg','outdoor'), started_at, duration_s, moving_s,
      distance_m, elevation_gain_m, avg_power, np, tss, avg_cadence, max_power,
      journey_id NULL, start_m NULL, end_m NULL, workout_id NULL, notes)
ride_samples(ride_id, t, power, cadence, speed_kmh, dist_m, grade, hr NULL)  -- 1 Hz
ride_bests(ride_id, duration_s, watts)            -- 5,10,30,60,300,600,1200,3600 s
ride_zone_time(ride_id, zone, seconds)

workouts(id, owner_id NULL /*NULL = built-in*/, name, description, steps_json, shared)
share_links(token PK, user_id, kind ('journey','ride','live'), target_id, created_at, revoked_at NULL)
```

Journey progress is **derived**, not stored: `SUM(rides.end_m - start_m)` per journey (per user for solo/race, across all members for team). Sequential overflow: when a ride crosses `total_m`, it's split into two contributions (finish journey A, start journey B at 0).

1 Hz rows ≈ 3,600 per hour; years of riding stay well under a few GB.

## 4. Physics & SIM mode

**Virtual speed**: integrate kinetic energy every second, so speed changes smoothly instead of jumping:

```
P_net = P_rider·η − (Crr·m·g·cosθ + m·g·sinθ + ½·ρ·CdA·v²)·v
½·m·v²  +=  P_net · dt
```
Defaults: η=0.97, Crr=0.004, CdA=0.32 m², ρ=1.2 kg/m³, m = rider + bike weight. θ = **real** smoothed grade at the avatar's position.

**SIM command**: FTMS op `0x11` Set Indoor Bike Simulation Parameters (wind 0.001 m/s, grade 0.01 %, Crr 0.0001, Cw 0.01 kg/m).
Sent grade = `real_grade × sim_difficulty`, clamped to ±15 %. It's sent only when it changes by ≥0.2 % or every 5 s, through the existing one-command-at-a-time queue.

**Route processing at GPX upload**: resample to 10 m → smooth elevation (≈100 m moving window) → compute grade → clamp → store `journey_points`. Reject a GPX that has no elevation.

## 5. Pages

- `/ride`: pick journey or workout → connect trainer → full-screen map with metric overlay → stop → summary → share image.
- `/journeys`, `/journeys/:id`: map with the route; **each ride's contribution drawn as a coloured segment** (click → ride); km / %, ETA at current pace; race leaderboard / team members.
- `/rides`, `/rides/:id`: stats, power/cadence/speed charts, the route segment covered, export FIT/TCX.
- `/dashboard`: heatmap, volume, power curve, fitness/fatigue, zones.
- `/workouts`: library + builder.
- `/settings`: weight, FTP, difficulty, share links (revoke).
- `/admin`: invites.
- `/s/:token`: public share pages (journey / ride / live).

## 6. Roadmap

**Spike 0, before any code: confirm the D500 supports SIM mode.** In the prototype (`prototype/index.html`), read the Fitness Machine Feature characteristic (`0x2ACC`) and check the "Indoor Bike Simulation Parameters supported" bit. Then send `0x11` with a few grades and feel the resistance change. Also check that Wake Lock keeps the phone awake. **If SIM isn't supported, the journey ride falls back to ERG/free ride + physics.**

*Results (real D500, Android Chrome):* simulation is advertised in `0x2ACC` (targets: resistance, power, indoor bike simulation, spin down; data: avg speed, cadence, power). Wake Lock keeps the screen on. Whether the resistance follows the `0x11` grade is still to be confirmed; it only matters from v1 commit 12.

**v1: Journey + live map (the chosen MVP)**
1. Skeleton: axum + askama + htmx + Tailwind/daisyUI + SQLite migrations + docker compose + backup container + login (bootstrap admin invite).
2. GPX upload + route processing + journey map page (solo only, one active journey).
3. Ride screen: BLE modules ported from `prototype/index.html`, SIM mode, physics, live avatar and overlay, IndexedDB buffer, upload on finish.
4. Post-ride: ride detail page + journey progress with per-ride contribution segments.

**v2: Training**: ERG workouts (builder + library), dashboard charts (heatmap, volume, power curve, CTL/ATL/TSB, zones), FIT/TCX export.

**v3: Social**: invites for other users, race and team journeys, journey queue, share links, live tracking (SSE), share image, outdoor FIT/GPX import.

**Later**: BLE heart-rate sensor support.

## 7. Open points
- Domain name / subdomain for NPM.
- UI language: English or French?
- Race leaderboard rule: absolute km, or km since joining?
- Avatar look: coloured dot with initials (simple) vs. custom icon per user.
