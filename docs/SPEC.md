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
| What counts | Indoor rides auto-count toward the active journey. **Outdoor rides**: their real km are added to the journey, either **live from the phone's GPS** (§7) or later through a FIT/GPX import (the avatar jumps forward). |
| Outdoor live | The phone rides outdoors as a third ride mode: it streams GPS fixes to the server, which computes distance and speed and moves the rider along the selected journey. No trainer involved. Android Chrome only, screen kept on (§7). |
| Live view | Another device or a public share link can watch the avatar move in real time. |
| Sharing | Revocable random-token links for: journey progress page, single ride summary, live tracking. Private by default. |
| Strava | **No API.** A "Share" button generates a PNG (distance, % of journey, mini map) and opens the Android share sheet (Web Share API with files), plus a FIT/TCX download for a manual upload. |
| Workouts | In-app builder (steps: duration + watts or %FTP, ramps, repeats) + built-in library (endurance, sweet spot, VO2max, FTP test). |
| Dashboard | Calendar heatmap (km / time toggle), weekly/monthly volume, power curve and bests with estimated FTP, fitness/fatigue (TSS → CTL/ATL/TSB), time in power zones. |
| Ride layout (phone) | **Full-screen map with metric cards overlaid** (top: W / rpm / km/h; bottom: grade, elevation profile strip, journey %). |
| Existing app | Rewrite. Reuse the FTMS parsing / control-point code from `prototype/index.html`. History starts fresh. |
| Avatars | **Low-poly 3D riders** (see §6). Each user picks a character and one main colour from a fixed palette; that colour also themes the website. The map marker is a pre-rendered sprite sheet, so the ride page does no 3D work. |
| Backups | Nightly `sqlite3 .backup` snapshot container, keep the last N copies in a mounted folder. |

## 2. Architecture

```
Android / laptop browser ──HTTPS──► NPM (other host) ──HTTP──► ubuntu:8005 ─► app (axum)
   │ Web Bluetooth (indoor)                                                    │
   ├─ D500 (FTMS)                                                    SQLite (volume ./data)
   └─ Geolocation (outdoor, phone)                                   backup container ─► ./backups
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
- `app`: multi-stage build (rust builder → tailwind CLI → `debian:stable-slim` runtime), `ports: "8005:8005"`, volume `./data:/data`.
- `backup`: tiny image with `sqlite3` + cron, nightly `.backup` into `./backups`, keeps the last 14.
- NPM (other host): proxy host → `http://<server-ip>:8005`, websockets on, and in *Advanced* add `proxy_buffering off;` so SSE isn't buffered.
- Bootstrap: on first start, if no users exist, the app prints a one-time **admin invite link** to the logs.
- Login rate limiting (the server is public).

## 3. Data model (SQLite)

```
users(id, username UNIQUE, pw_hash, is_admin, weight_kg, bike_weight_kg DEFAULT 9,
      ftp_w, sim_difficulty DEFAULT 0.5,
      avatar_kind DEFAULT 'rouleur', avatar_color DEFAULT 'red', created_at)
avatar_sheets(kind, color, model_version, png BLOB, created_at)   -- PK (kind, color, model_version)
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

-- Outdoor live rides (§7)
rides.live            INTEGER NOT NULL DEFAULT 0      -- 1 while an outdoor ride is still receiving fixes
ride_track(ride_id, seq, t_ms, lat, lon, accuracy_m, alt_m NULL, speed_mps NULL, accepted)
                                                       -- raw GPS fixes, PK (ride_id, seq); owner-only
outdoor_state(ride_id PK, last_seq, last_lat, last_lon, last_t_ms, last_acc_m,
              last_alt_m, climb_m, updated_at)         -- the processor's state between batches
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
Sent grade = `real_grade × sim_difficulty + gear × 0.5 %`, clamped to ±15 %. It's sent only when it changes by ≥0.2 % or every 5 s, through the existing one-command-at-a-time queue.

**Gears** (`ride/gears.js`): an on-screen slider with −/+ buttons, gears −10…+16, each adding 0.5 % to the grade the trainer feels, so it works on the flat too. It changes the resistance only, never the virtual speed, which still comes from power on the real grade. **Auto-shift** keeps the cadence near 70 rpm: it averages 3 s of cadence and, outside 70 ± 4 rpm, shifts 1–3 gears (easier when too slow, harder when too fast), then ignores 1.5 s of readings while the trainer and legs react. Below 30 rpm (coasting, stopped) it holds. A manual shift turns auto-shift off.

**Route processing at GPX upload**: resample to 10 m → smooth elevation (≈100 m moving window) → compute grade → clamp → store `journey_points`. Reject a GPX that has no elevation.

## 5. Pages

- `/ride`: pick journey or workout → connect trainer → full-screen map with metric overlay → stop → summary → share image.
- `/ride/outdoor`: pick journey → start GPS → full-screen journey map with metric overlay → finish → ride detail (§7).
- `/journeys`, `/journeys/:id`: map with the route; **each ride's contribution drawn as a coloured segment** (click → ride); km / %, ETA at current pace; race leaderboard / team members.
- `/rides`, `/rides/:id`: stats, power/cadence/speed charts, the route segment covered, export FIT/TCX.
- `/dashboard`: heatmap, volume, power curve, fitness/fatigue, zones.
- `/workouts`: library + builder.
- `/settings`: weight, FTP, difficulty, **avatar (character + colour, live 3D preview)**, share links (revoke).
- `/admin`: invites.
- `/s/:token`: public share pages (journey / ride / live).

## 6. Avatars

Decided on 2026-12-04, from the concept gallery (eight characters, five kept).

### Characters and colour
- **Characters**: `rouleur` (modern pro), `ours` (bear), `bolt` (robot), `manchot` (penguin), `grimpeur` (1950s climber: cloth cap, goggles, spare tyre). Low-poly, flat-shaded, built from primitives in three.js code (no model files).
- **One main colour** per user, from a **fixed palette** of about 10 colours, defined once in Rust (`key → hex`, plus a readable text colour for each). The jersey, helmet and accents use it; darker and lighter shades are derived from it. Two riders may share a colour: the name label tells them apart.
- **The colour themes the website**: `base.html` sets daisyUI's `--color-primary` / `--color-primary-content` from the user's palette entry (light and dark themes). Logged-out pages use the default. On maps, the ridden part of the route uses the user's colour; the route line becomes neutral so it never clashes with a blue rider.
- New users pick their rider at the end of signup. Existing users get `rouleur`/`red` from the migration and a "Pick your rider" banner until they save one.

### Rendering: sprite sheets, no 3D during rides
- three.js (pinned, vendored in `static/vendor/`) is loaded **only** to preview a rider on `/settings` and to **bake sprite sheets**. The ride page, the journey views and the share or live pages only show a PNG.
- **Sheet** for one (character, colour, model version): one row per heading, **16 headings** (22.5° steps) seen from a fixed map camera (about 50° down). Each row has 8 pedal frames for each pedalling pose (seated, standing, tuck), plus 1 stopped frame. 96 px cells (shown at 48 CSS px, sharp at 2×).
- Sheets are shared: everyone who picks Ours in Blue uses the same sheet. The browser that needs a missing sheet bakes it and uploads it (`PUT /api/avatars/{kind}/{color}/{version}`: logged in, PNG only, size capped). `GET /avatars/{kind}/{color}/{version}.png` is served with `Cache-Control: immutable`. Bumping `AVATAR_MODEL_VERSION` in the JS re-bakes sheets lazily.
- A missing sheet is baked on `/settings` when saving, or on `/ride` **before** the ride starts (one-off, about a second). Until then the old initials dot is the fallback.

### On the ride map
- Leaflet marker drawn as a CSS sprite: the row comes from the **route bearing** at the rider's position (map stays north-up), and the pedal frame advances at the **real cadence** from the trainer. Wheels turn with the frames; the marker moves at the simulated speed.
- **Poses**, chosen by a pure function (unit tested) with hysteresis so the pose doesn't flicker:
  - *standing* (out of the saddle, bike rocking) when grade ≥ 8 %, back to seated below 6 %;
  - *tuck* (flat back, hands in the drops) when grade ≤ −3 % and speed ≥ 40 km/h, back above −2 % or below 35 km/h;
  - *freewheel* (seated, cranks level, frame frozen) when cadence = 0 and still moving;
  - *stopped* (left foot down, bike leaning) below 1 km/h.
- **Name label** above the rider, **only while riding** (ride page, live tracking, race riders). Static views show the rider without a label.

### Where the rider appears
Ride map; journey progress view (static frame at the current position, heading along the route); `/settings` (live 3D preview next to the palette); in v3, the share image and the live tracking page, and other riders in race journeys.

### Later
A 3D **chase-cam** panel on the ride page (procedural low-poly landscape along the GPX road, real elevation), toggled with the map on the phone. Not before the map marker is done.

## 7. Outdoor rides (live GPS)

Added on 2026-12-04. The phone goes on the handlebars (or in a pocket) on a real ride. It sends its GPS fixes to `bike.yrieix.ch`; the server turns them into distance and speed, and the rider moves along the selected journey by the same number of km. It's the indoor ride with the trainer swapped for the GPS.

### What the server computes
The server is the source of truth: distance, speed, moving time, climb and the journey position are all computed there, from the raw fixes. A pure module (`src/outdoor/track.rs`, unit tested) processes each batch:
- **Drop** a fix when its accuracy is worse than 25 m, its time doesn't increase, or it implies more than 100 km/h from the last accepted fix (a GPS jump).
- **Moving** when the fix's Doppler speed (`coords.speed`) is ≥ 2 km/h, or, without it, when the distance over time is. Stationary fixes add no distance, so GPS wander at a café stop doesn't count.
- **Distance**: haversine between accepted moving fixes. A gap (tunnel, no signal) is bridged by a straight line when its average speed is plausible, which slightly undercounts a winding road.
- **Speed** shown: Doppler speed when the phone gives it, else distance/time, smoothed over ~5 s.
- **Climb**: GPS altitude smoothed, then summed with a 5 m hysteresis. Phone altitude is noisy, so this is approximate.
- `duration_s` = first to last fix; `moving_s` = time spent moving.

Raw fixes are kept in `ride_track`, so a ride can be reprocessed if the filters improve.

### The journey
- The ride is created when the rider taps **Start**: `start_m` = where the user stands on the journey at that moment. Each batch updates `distance_m`, `moving_s`, `end_m = min(start_m + distance, total_m)`. Journey progress (`SUM(end_m - start_m)`) therefore includes the live ride with no extra code, and the journey page shows it moving.
- One live ride per user. Starting an indoor ride while an outdoor ride is live asks to finish it first, so the two can't claim the same stretch.
- The rider on the map uses the **virtual route**: heading from the route bearing, pose from the route grade and the real speed. There is no cadence, so the pedal frame advances at an assumed 85 rpm while moving and freezes when stopped.

### Protocol
| Call | Body | Answer |
|---|---|---|
| `POST /api/outdoor` | `{id (UUID from the phone), journey_id, started_at}` | the ride, `start_m`, journey route summary. Same id twice → same ride. |
| `POST /api/outdoor/{id}/fixes` | `{fixes: [[seq, t_ms, lat, lon, accuracy_m, alt_m?, speed_mps?], …]}`, in order | `{acked_seq, distance_m, moving_s, speed_kmh, climb_m, journey_m, journey_pct}` |
| `POST /api/outdoor/{id}/finish` | — | final summary + ride URL |
| `GET /api/outdoor/live` | — | the user's live ride, if any (resume after a reload or a phone restart) |

- `seq` increases by 1 per fix. The server ignores `seq ≤ last_seq`, so a retried batch is applied once. At most 600 fixes per batch.
- The phone sends a batch **every 5 s**. Each fix is written to **IndexedDB first**; a fix leaves the queue only once the server acks its `seq`. With no signal (common in the countryside) the queue grows and is flushed, in order, when the network comes back. Retries back off up to 60 s.
- Same auth as the rest (session cookie). Rate limited per user (one batch per second is plenty).
- A live ride that receives nothing for **3 hours** is finished by a background task (phone died, rider forgot). The phone offers *resume* or *finish* when it finds a live ride on `/ride/outdoor`.

### The phone screen (`/ride/outdoor`)
- Same layout as the indoor ride: full-screen **journey** map (the virtual route, not the real roads) with the rider sprite. Cards: km/h, km, moving time, journey %. A status chip: GPS accuracy, and *offline · N fixes queued* when the queue isn't draining.
- The numbers come from the server's last ack. While offline the phone adds a rough local estimate for the queued fixes (shown muted) so the screen doesn't freeze; the server's figures replace it once sent.
- **Start** triggers the location permission prompt (needs a click, like BLE). **Finish** is a long press, so a pocket can't end the ride.
- **Pocket mode**: a black screen with only the big numbers, unlocked by a long press. Saves battery on OLED screens and ignores pocket touches.

### Browser limits (the hard part)
- **The screen must stay on.** Android Chrome stops delivering `watchPosition` fixes when the screen is off or the tab is hidden, and there is no background geolocation for web pages. The page holds a **Screen Wake Lock** (re-taken on `visibilitychange`), the same as the indoor ride. If the rider switches app or locks the phone, the track has a gap; the server bridges it with a straight line (above) and the status chip says so on return.
- `enableHighAccuracy: true`, `maximumAge: 0`. HTTPS is already there.
- **Battery**: GPS plus a lit screen is a real drain over a long ride. Pocket mode helps; a power bank is the fallback. The spike measures it.
- A real background tracker would need a native app, which is out of scope. For rides recorded only on the Garmin, the v3 FIT/GPX import remains.

### Privacy
The real GPS track reveals where the user lives. It is shown only to its owner: the ride detail page draws it on a second map. Everything shared (live tracking, share links, race views, the share image) shows the **virtual** journey position only, never real coordinates.

### Later
- Outdoor rides export as FIT/GPX with the **real** track (v2's export), so they can go to Strava as normal GPS rides.
- The v3 FIT/GPX import refuses (or offers to replace) a file that overlaps in time with a live-tracked ride, so the km aren't counted twice.
- A BLE speed/cadence or power sensor on the real bike could feed the same screen (Web Bluetooth, standard services). Not planned.

## 8. Roadmap

**Spike 0, before any code: confirm the D500 supports SIM mode.** In the prototype (`prototype/index.html`), read the Fitness Machine Feature characteristic (`0x2ACC`) and check the "Indoor Bike Simulation Parameters supported" bit. Then send `0x11` with a few grades and feel the resistance change. Also check that Wake Lock keeps the phone awake. **If SIM isn't supported, the journey ride falls back to ERG/free ride + physics.**

*Results (real D500, Android Chrome):* simulation is advertised in `0x2ACC` (targets: resistance, power, indoor bike simulation, spin down; data: avg speed, cadence, power). Wake Lock keeps the screen on. The resistance follows the `0x11` grade presets: **SIM mode confirmed, no fallback needed.**

**v1: Journey + live map (the chosen MVP)**
1. Skeleton: axum + askama + htmx + Tailwind/daisyUI + SQLite migrations + docker compose + backup container + login (bootstrap admin invite).
2. GPX upload + route processing + journey map page (solo only, one active journey).
3. Ride screen: BLE modules ported from `prototype/index.html`, SIM mode, physics, live avatar and overlay, IndexedDB buffer, upload on finish.
4. Post-ride: ride detail page + journey progress with per-ride contribution segments.

**v1.5: Avatars** (§6, before v2): palette + UI theming, five low-poly riders with poses, sprite-sheet baking, avatar picker, sprite marker on the ride map and the journey progress view.

**v1.6: Outdoor live** (§7): GPS spike, server-side track processing, live outdoor ride page with offline queue, real track on the ride detail. Doesn't depend on the avatars (it falls back to the initials dot), so it can swap places with v1.5.

**v2: Training**: ERG workouts (builder + library), dashboard charts (heatmap, volume, power curve, CTL/ATL/TSB, zones), FIT/TCX export.

**v3: Social**: invites for other users, race and team journeys, journey queue, share links, live tracking (SSE), share image, outdoor FIT/GPX import. The share image, live page and race riders use the avatar sprites.

**Later**: BLE heart-rate sensor support.

## 9. Open points
- ~~Domain name~~: `bike.yrieix.ch`.
- UI language: English or French?
- Race leaderboard rule: absolute km, or km since joining?
- ~~Avatar look~~: decided, see §6.
