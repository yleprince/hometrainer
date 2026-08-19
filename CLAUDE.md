# Personal Cycling Training Tool

## Overview
A personal training tool for a Van Rysel D500 smart trainer. Browser-based app only (no native mobile app). Explicitly NOT a Zwift-style app — no virtual shifting, no Zwift Click/Cog support.

## Hardware
- Trainer: Van Rysel D500 smart trainer
- Connectivity: Bluetooth FTMS (Fitness Machine Service) — open standard, no reverse engineering needed
- Zwift Click/Cog integration: out of scope (proprietary/encrypted protocol, unnecessary for this use case)

## Architecture
1. **Browser app** (Chrome/Edge only — Web Bluetooth is unsupported in Safari on macOS/iOS)
   - Runs on a laptop or Android tablet next to the bike (not an iPad)
   - Connects directly to the trainer via Web Bluetooth (`navigator.bluetooth`)
   - Subscribes to the FTMS Indoor Bike Data characteristic for live power/cadence/speed
   - Writes to the FTMS Control Point characteristic to set ERG targets / simulated grade
   - Buffers live samples locally in IndexedDB during a ride (resilience against network drops)
2. **Home server** (existing self-hosted Ubuntu server, LAN only — no internet exposure needed for this project)
   - Small backend API + database (SQLite is enough to start)
   - Receives completed session uploads from the browser app over the local network
   - Serves a history/dashboard view

## Key technical constraints
- Web Bluetooth requires HTTPS (or `localhost`) and pairing must be triggered by a real user click — no auto-connect on page load.
- FTMS Control Point requires a "request control" op code handshake before it accepts target-power/grade commands; the trainer replies with a status notification. Confirmed on the D500: Request Control (`0x00`) followed by Start/Resume (`0x07`) is required before Set Target Power (`0x05`) is accepted — done once per connection in `acquireControl()`.
- Control Point commands must be sent one at a time — write, then wait for the matching `0x80` response indication (or timeout), before sending the next op code.
- BLE connections drop if the device sleeps or the tab is backgrounded — need a manual reconnect path; don't assume the connection survives an entire unattended ride.

## Feature scope
- Live dashboard: power, cadence, speed
- Structured workouts: step-based (duration + target power), client-side scheduler pushes new ERG targets at each transition
- Ride history: logged to the home server, with a dashboard for review

## Explicitly out of scope
- Zwift Click / Cog virtual shifting support
- iOS/Safari support (Web Bluetooth unavailable)
- Internet-facing access to the home server (LAN only is sufficient)

## Suggested build order
1. ✅ Live read-only telemetry (FTMS notifications) — validates the BLE pipeline
2. ✅ Control Point writes — confirm a fixed ERG target actually changes trainer resistance
3. Workout scheduler on top of that
4. IndexedDB buffering + home-server logging + history dashboard

## Status
- Single-file app: [index.html](index.html) — no build step, no dependencies.
- Phase 1 (telemetry) and Phase 2 (ERG control) are implemented and confirmed working against a real D500.
  - Phase 1: connects via `navigator.bluetooth`, subscribes to Indoor Bike Data, parses flags-driven payload for speed/cadence/power.
  - Phase 2: subscribes to the Control Point characteristic, runs the request-control/start-resume handshake on connect, and exposes a manual ERG target-power input wired to Set Target Power (`0x05`).
- Next up: Phase 3, the step-based workout scheduler (duration + target power steps, auto-advancing ERG targets) on top of the existing `setTargetPower()`/`sendControlPointCommand()` plumbing.
