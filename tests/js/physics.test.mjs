import { test } from "node:test";
import assert from "node:assert/strict";

import { DEFAULT_RIDER_KG, steadySpeedMps, step, totalMassKg } from "../../static/js/ride/physics.js";

const kmh = (mps) => mps * 3.6;

/** Rides `seconds` at a constant power and grade, 1 s ticks, from `v0`. */
function ride(seconds, powerW, grade, massKg = 80, v0 = 0) {
  let v = v0;
  let distanceM = 0;
  const speeds = [];
  for (let t = 0; t < seconds; t++) {
    const s = step(v, powerW, grade, massKg, 1);
    v = s.speedMps;
    distanceM += s.distanceM;
    speeds.push(v);
  }
  return { v, distanceM, speeds };
}

test("200 W on the flat settles around 34 km/h", () => {
  const steady = steadySpeedMps(200, 0, 80);
  assert.ok(Math.abs(kmh(steady) - 34.4) < 0.5, kmh(steady));
  const { v } = ride(180, 200, 0);
  assert.ok(Math.abs(v - steady) / steady < 0.01, `${kmh(v)} vs ${kmh(steady)}`);
});

test("speed changes smoothly", () => {
  const { speeds } = ride(30, 300, 0);
  assert.ok(kmh(speeds[0]) < 15, "no instant jump to cruising speed: " + kmh(speeds[0]));
  for (let i = 1; i < speeds.length; i++) assert.ok(speeds[i] >= speeds[i - 1]);

  // Easing off: speed decays over many seconds rather than dropping.
  const cruising = steadySpeedMps(250, 0, 80);
  const coast = ride(5, 0, 0, 80, cruising);
  assert.ok(coast.v > cruising * 0.7, kmh(coast.v));
});

test("climbs are slow, heavier riders slower", () => {
  const climb = kmh(steadySpeedMps(250, 8, 80));
  assert.ok(climb > 12 && climb < 14, climb); // ≈ 12.8 km/h by hand
  assert.ok(kmh(steadySpeedMps(250, 8, 95)) < climb - 1);
  // Grade barely matters for the same rider on the flat vs 0.5 %.
  assert.ok(kmh(steadySpeedMps(250, 0.5, 80)) < kmh(steadySpeedMps(250, 0, 80)));
});

test("coasting down a descent from a standstill gets rolling", () => {
  const { v } = ride(120, 0, -6);
  assert.ok(kmh(v) > 45, kmh(v));
});

test("no pedalling on a climb: stops and never rolls backwards", () => {
  const { v, speeds } = ride(60, 0, 6, 80, 5);
  assert.equal(v, 0);
  assert.ok(speeds.every((s) => s >= 0));
  assert.equal(ride(10, 0, 6).v, 0, "stays put from a standstill");
});

test("distance is the integral of speed", () => {
  const steady = steadySpeedMps(200, 0, 80);
  const { distanceM } = ride(60, 200, 0, 80, steady);
  assert.ok(Math.abs(distanceM - steady * 60) < 1, distanceM);
});

test("bad power readings count as 0 W", () => {
  for (const power of [null, undefined, -20, NaN]) {
    assert.equal(step(0, power, 0, 80, 1).speedMps, 0, String(power));
  }
});

test("mass is rider plus bike, with a default rider", () => {
  assert.equal(totalMassKg(72, 9), 81);
  assert.equal(totalMassKg(null, 9), DEFAULT_RIDER_KG + 9);
});
