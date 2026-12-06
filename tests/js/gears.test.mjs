import { test } from "node:test";
import assert from "node:assert/strict";

import {
  AutoShift, MAX_GEAR, MIN_GEAR, gearOffsetPercent, shiftGear,
} from "../../static/js/ride/gears.js";
import { trainerGrade } from "../../static/js/ride/sim.js";

test("each gear adds half a percent to the trainer grade", () => {
  assert.equal(gearOffsetPercent(0), 0);
  assert.equal(gearOffsetPercent(3), 1.5);
  assert.equal(gearOffsetPercent(-2), -1);
  assert.equal(trainerGrade(0, 0.5, gearOffsetPercent(4)), 2, "works on the flat");
  assert.equal(trainerGrade(6, 0.5, gearOffsetPercent(-2)), 2);
  assert.equal(trainerGrade(20, 1, gearOffsetPercent(MAX_GEAR)), 15, "still clamped");
});

test("gears stay within range", () => {
  assert.equal(shiftGear(0, 1), 1);
  assert.equal(shiftGear(MAX_GEAR, 2), MAX_GEAR);
  assert.equal(shiftGear(MIN_GEAR, -1), MIN_GEAR);
});

/** Feeds 1 Hz readings from `fromS`; returns the first non-zero shift and when. */
function ride(auto, rpm, fromS, seconds) {
  for (let t = fromS; t < fromS + seconds; t++) {
    const delta = auto.update(typeof rpm === "function" ? rpm(t) : rpm, t * 1000);
    if (delta !== 0) return { delta, atS: t };
  }
  return null;
}

test("holds around 70 rpm", () => {
  const auto = new AutoShift();
  assert.equal(ride(auto, (t) => 70 + ((t % 3) - 1) * 3, 0, 60), null);
});

test("eases when the cadence drops, harder when it rises", () => {
  assert.deepEqual(ride(new AutoShift(), 62, 0, 10), { delta: -1, atS: 2 });
  assert.deepEqual(ride(new AutoShift(), 80, 0, 10), { delta: 1, atS: 2 });
  assert.equal(ride(new AutoShift(), 45, 0, 10).delta, -3, "far off: several gears at once");
  assert.equal(ride(new AutoShift(), 120, 0, 10).delta, 3, "capped");
});

test("waits for the new gear to settle before shifting again", () => {
  const auto = new AutoShift();
  assert.deepEqual(ride(auto, 60, 0, 10), { delta: -1, atS: 2 });
  // Readings in the 1.5 s after the shift are ignored, then 3 more are needed.
  assert.deepEqual(ride(auto, 60, 3, 10), { delta: -1, atS: 6 });
});

test("holds while coasting or without data", () => {
  assert.equal(ride(new AutoShift(), 0, 0, 30), null);
  assert.equal(ride(new AutoShift(), 20, 0, 30), null);
  assert.equal(ride(new AutoShift(), null, 0, 30), null);
});

test("enabling it starts from fresh readings", () => {
  const auto = new AutoShift();
  ride(auto, 50, 0, 2); // not enough readings yet
  auto.reset(2000);
  assert.equal(ride(auto, 70, 2, 30), null, "the old slow readings are gone");
});
