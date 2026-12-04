import { test } from "node:test";
import assert from "node:assert/strict";

import { Route } from "../../static/js/ride/route.js";
import { RideSession, MAX_TICK_S } from "../../static/js/ride/session.js";
import { GradeSender, RESEND_MS, trainerGrade } from "../../static/js/ride/sim.js";
import { steadySpeedMps } from "../../static/js/ride/physics.js";

test("the trainer gets the grade × difficulty, clamped to ±15 %", () => {
  assert.equal(trainerGrade(8, 0.5), 4);
  assert.equal(trainerGrade(8, 1), 8);
  assert.equal(trainerGrade(20, 1), 15);
  assert.equal(trainerGrade(-20, 0.9), -15);
  assert.equal(trainerGrade(3.333, 0.5), 1.67, "FTMS resolution");
  assert.ok(Object.is(trainerGrade(-0.001, 0.5), 0), "no negative zero");
  assert.equal(trainerGrade(12, 0), 0);
});

test("a grade is sent on a ≥ 0.2 % change or every 5 s", () => {
  const sender = new GradeSender();
  assert.ok(sender.due(1, 0), "the first grade is always sent");
  sender.sent(1, 0);
  assert.ok(!sender.due(1.1, 1000));
  assert.ok(!sender.due(0.85, 1000));
  assert.ok(sender.due(1.2, 1000));
  assert.ok(sender.due(0.8, 1000));
  assert.ok(!sender.due(1, RESEND_MS - 1));
  assert.ok(sender.due(1, RESEND_MS), "resent every 5 s");
  sender.reset();
  assert.ok(sender.due(1, 1), "after a reconnect");
});

// 10 km, flat for 5 km then 5 % up.
const points = [];
for (let i = 0; i <= 1000; i++) {
  const d = i * 10;
  points.push([48 + d / 111195, -3, d < 5000 ? 0 : (d - 5000) * 0.05, d, d < 5000 ? 0 : 5]);
}
const route = new Route({ id: 1, name: "Test", total_m: 10000, points });

test("rides along the route at the virtual speed", () => {
  const ride = new RideSession({ route, startM: 1000, massKg: 80 });
  let state;
  for (let t = 0; t < 300; t++) state = ride.tick(200, 1);
  // Mostly at ~34 km/h on the flat after the start.
  assert.ok(state.coveredM > 2600 && state.coveredM < 2900, state.coveredM);
  assert.equal(state.positionM, 1000 + state.coveredM);
  assert.ok(Math.abs(state.lat - (48 + state.positionM / 111195)) < 1e-9);
  assert.equal(state.grade, 0);
  assert.ok(state.movingS > 290);
  assert.ok(Math.abs(state.progress - state.positionM / 10000) < 1e-12);
});

test("slows down on the climb", () => {
  const ride = new RideSession({ route, startM: 5500, massKg: 80 });
  let state;
  for (let t = 0; t < 120; t++) state = ride.tick(200, 1);
  assert.equal(state.grade, 5);
  assert.ok(Math.abs(state.speedMps - steadySpeedMps(200, 5, 80)) < 0.05);
});

test("stops at the end of the journey", () => {
  const ride = new RideSession({ route, startM: 9990, massKg: 80 });
  let state;
  for (let t = 0; t < 30; t++) state = ride.tick(300, 1);
  assert.equal(state.positionM, 10000);
  assert.equal(state.finished, true);
  assert.equal(state.speedMps, 0);
  assert.equal(new RideSession({ route, startM: 20000, massKg: 80 }).startM, 10000, "start clamped");
});

test("long gaps between ticks are capped", () => {
  const capped = new RideSession({ route, massKg: 80 });
  const ticked = new RideSession({ route, massKg: 80 });
  capped.tick(250, 60);
  ticked.tick(250, MAX_TICK_S);
  assert.equal(capped.positionM, ticked.positionM);
  assert.equal(capped.tick(250, -1).positionM, capped.positionM, "a negative dt does nothing");
});

test("no power: the clock stops once the avatar has stopped", () => {
  const ride = new RideSession({ route, massKg: 80 });
  ride.tick(0, 1);
  ride.tick(0, 1);
  assert.equal(ride.snapshot().movingS, 0);
  assert.equal(ride.snapshot().positionM, 0);
});
