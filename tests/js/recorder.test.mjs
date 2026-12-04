import { test } from "node:test";
import assert from "node:assert/strict";

import { MIN_RIDE_S, RideRecorder } from "../../static/js/ride/recorder.js";
import { Route } from "../../static/js/ride/route.js";
import { RideSession } from "../../static/js/ride/session.js";
import { MemoryStore } from "../../static/js/ride/store.js";

// 10 km flat.
const points = [];
for (let i = 0; i <= 1000; i++) points.push([48 + (i * 10) / 111195, -3, 50, i * 10, 0]);
const route = new Route({ id: 3, name: "Flat", total_m: 10000, points });

/** Rides `seconds` at `powerW`, one tick per second, recording each tick. */
async function ride(recorder, session, seconds, powerW = 200) {
  for (let s = 0; s < seconds; s++) {
    const state = session.tick(powerW, 1);
    recorder.record(1, { powerW, cadenceRpm: 85.26, state });
  }
  await recorder.writes;
}

test("records one sample per second with the ride's state", async () => {
  const store = new MemoryStore();
  const recorder = new RideRecorder(store);
  const session = new RideSession({ route, startM: 1200, massKg: 80 });
  const started = await recorder.start({ userId: 1, journeyId: 3, startM: 1200, now: 1000, id: "r1" });
  assert.equal(started.status, "recording");

  await ride(recorder, session, 60);
  const samples = await store.samples("r1");
  assert.equal(samples.length, 60);
  assert.deepEqual(samples.map((s) => s.t), Array.from({ length: 60 }, (_, i) => i + 1));
  const last = samples[59];
  assert.equal(last.power, 200);
  assert.equal(last.cadence, 85.3);
  assert.equal(last.grade, 0);
  assert.ok(Math.abs(last.dist_m - (session.positionM - 1200)) < 0.06);
  assert.ok(Math.abs(last.speed_kmh - session.speedMps * 3.6) < 0.006);

  const saved = await store.getRide("r1");
  assert.equal(saved.elapsedS, 60);
  assert.equal(saved.positionM, session.positionM);
  assert.equal(saved.movingS, session.movingS);
});

test("an unfinished ride is picked up after a reload", async () => {
  const store = new MemoryStore();
  const first = new RideRecorder(store);
  const before = new RideSession({ route, startM: 0, massKg: 80 });
  await first.start({ userId: 1, journeyId: 3, startM: 0, id: "r2" });
  await ride(first, before, 30);

  // The page reloads: a new recorder on the same store.
  const second = new RideRecorder(store);
  assert.equal(await second.unfinished(2), null, "only the user's own rides");
  const found = await second.unfinished(1);
  assert.equal(found.id, "r2");
  second.resume(found);
  const after = new RideSession({
    route, startM: found.startM, positionM: found.positionM, movingS: found.movingS, massKg: 80,
  });
  assert.equal(after.positionM, before.positionM);
  assert.equal(after.speedMps, 0, "starts again from a standstill");
  await ride(second, after, 30);

  const samples = await store.samples("r2");
  assert.equal(samples.length, 60);
  assert.equal(samples[59].t, 60, "time carries on");
  assert.ok(samples[59].dist_m > samples[29].dist_m);

  const finished = await second.finish(5000);
  assert.equal(finished.status, "finished");
  assert.equal(finished.finishedAt, 5000);
  assert.equal(await second.unfinished(1), null);
  assert.deepEqual((await second.finished(1)).map((r) => r.id), ["r2"]);
  assert.equal(second.recording, false);
});

test("pausing records nothing", async () => {
  const store = new MemoryStore();
  const recorder = new RideRecorder(store);
  const session = new RideSession({ route, massKg: 80 });
  await recorder.start({ userId: 1, journeyId: 3, startM: 0, id: "r3" });
  await ride(recorder, session, 20);
  // Paused: the page stops ticking, so nothing is recorded for a while…
  await ride(recorder, session, 20);
  const samples = await store.samples("r3");
  assert.equal(samples.at(-1).t, 40, "…and the clock doesn't count it");
});

test("a ride too short or that went nowhere is dropped", async () => {
  const store = new MemoryStore();
  const recorder = new RideRecorder(store);
  await recorder.start({ userId: 1, journeyId: 3, startM: 0, id: "short" });
  await ride(recorder, new RideSession({ route, massKg: 80 }), MIN_RIDE_S - 1);
  assert.equal(await recorder.finish(), null);
  assert.equal(await store.getRide("short"), null);
  assert.deepEqual(await store.samples("short"), []);

  await recorder.start({ userId: 1, journeyId: 3, startM: 0, id: "still" });
  await ride(recorder, new RideSession({ route, massKg: 80 }), 60, 0);
  assert.equal(await recorder.finish(), null, "no distance covered");
});

test("discard removes the ride and its samples", async () => {
  const store = new MemoryStore();
  const recorder = new RideRecorder(store);
  await recorder.start({ userId: 1, journeyId: 3, startM: 0, id: "gone" });
  await ride(recorder, new RideSession({ route, massKg: 80 }), 5);
  await recorder.discard();
  assert.deepEqual(await store.rides(), []);
  assert.deepEqual(await store.samples("gone"), []);
});

test("older unfinished rides are finished, the newest is offered", async () => {
  const store = new MemoryStore();
  await store.putRide({ id: "old", userId: 1, status: "recording", updatedAt: 1, startedAt: 1 });
  await store.putRide({ id: "new", userId: 1, status: "recording", updatedAt: 2, startedAt: 2 });
  const recorder = new RideRecorder(store);
  assert.equal((await recorder.unfinished(1)).id, "new");
  assert.equal((await store.getRide("old")).status, "finished");
});

test("missing power is recorded as null", async () => {
  const store = new MemoryStore();
  const recorder = new RideRecorder(store);
  const session = new RideSession({ route, massKg: 80 });
  await recorder.start({ userId: 1, journeyId: 3, startM: 0, id: "r4" });
  await recorder.record(1, { powerW: null, cadenceRpm: null, state: session.tick(0, 1) });
  const [sample] = await store.samples("r4");
  assert.equal(sample.power, null);
  assert.equal(sample.cadence, null);
});
