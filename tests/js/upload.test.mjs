import { test } from "node:test";
import assert from "node:assert/strict";

import { RideRecorder } from "../../static/js/ride/recorder.js";
import { MemoryStore } from "../../static/js/ride/store.js";
import { uploadBody, uploadPending, uploadRide } from "../../static/js/ride/upload.js";

/** A finished ride of `seconds` samples, stored on the device. */
async function finishedRide(store, id, { userId = 1, startedAt = 1_790_000_000_500, seconds = 20 } = {}) {
  const ride = {
    id, userId, journeyId: 4, kind: "sim", startedAt, startM: 100, status: "finished",
    elapsedS: seconds, positionM: 100 + seconds * 5, movingS: seconds, updatedAt: startedAt,
  };
  await store.putRide(ride);
  for (let t = 1; t <= seconds; t++) {
    await store.save(ride, { rideId: id, t, power: 180, cadence: 88.5, speed_kmh: 18, dist_m: t * 5, grade: 2.5 });
  }
  return ride;
}

/** A fetch that answers with `responses` in turn and remembers the requests. */
function fakeFetch(...responses) {
  const calls = [];
  const fn = async (url, init) => {
    calls.push({ url, init, body: JSON.parse(init.body) });
    const next = responses.shift();
    if (next instanceof Error) throw next;
    const { status = 201, json } = next;
    return {
      status,
      ok: status >= 200 && status < 300,
      json: async () => json,
      text: async () => JSON.stringify(json ?? {}),
    };
  };
  fn.calls = calls;
  return fn;
}

test("the upload body has compact samples and Unix seconds", async () => {
  const store = new MemoryStore();
  const ride = await finishedRide(store, "a", { seconds: 2 });
  assert.deepEqual(uploadBody(ride, await store.samples("a")), {
    id: "a",
    kind: "sim",
    journey_id: 4,
    started_at: 1_790_000_000,
    samples: [[1, 180, 88.5, 18, 5, 2.5], [2, 180, 88.5, 18, 10, 2.5]],
  });
});

test("an uploaded ride leaves the device", async () => {
  const store = new MemoryStore();
  const recorder = new RideRecorder(store);
  const ride = await finishedRide(store, "a");
  const fetch = fakeFetch({ json: { id: "a", url: "/rides/a", distance_m: 100 } });
  const saved = await uploadRide(recorder, ride, fetch);
  assert.equal(saved.url, "/rides/a");
  assert.equal(fetch.calls[0].url, "/api/rides");
  assert.equal(fetch.calls[0].init.method, "POST");
  assert.equal(fetch.calls[0].body.samples.length, 20);
  assert.equal(await store.getRide("a"), null);
  assert.deepEqual(await store.samples("a"), []);
});

test("a failed upload keeps the ride for later", async () => {
  const store = new MemoryStore();
  const recorder = new RideRecorder(store);
  await finishedRide(store, "a", { startedAt: 1 });
  await finishedRide(store, "b", { startedAt: 2 });

  // Offline: stops at the first ride, both stay.
  let result = await uploadPending(recorder, 1, fakeFetch(new TypeError("Failed to fetch")));
  assert.deepEqual(result.uploaded, []);
  assert.equal(result.failed.length, 1);
  assert.equal(result.failed[0].error.retry, true);
  assert.equal((await recorder.finished(1)).length, 2);

  // A server error or an HTML answer (e.g. a proxy page) is retried too.
  result = await uploadPending(recorder, 1, fakeFetch({ status: 502 }));
  assert.equal(result.failed[0].error.retry, true);
  result = await uploadPending(recorder, 1, fakeFetch({ status: 200, json: null }));
  assert.equal(result.failed[0].error.retry, true);
  assert.equal((await recorder.finished(1)).length, 2);

  // Back online: oldest first.
  const fetch = fakeFetch({ json: { id: "a" } }, { json: { id: "b" } });
  result = await uploadPending(recorder, 1, fetch);
  assert.deepEqual(result.uploaded.map((r) => r.id), ["a", "b"]);
  assert.deepEqual(fetch.calls.map((c) => c.body.id), ["a", "b"]);
  assert.deepEqual(await store.rides(), []);
});

test("a refused ride is kept but not sent again", async () => {
  const store = new MemoryStore();
  const recorder = new RideRecorder(store);
  await finishedRide(store, "bad", { startedAt: 1 });
  await finishedRide(store, "good", { startedAt: 2 });
  const result = await uploadPending(
    recorder, 1, fakeFetch({ status: 422, json: { error: "nope" } }, { json: { id: "good" } }),
  );
  assert.deepEqual(result.uploaded.map((r) => r.id), ["good"], "the next ride still goes");
  assert.equal(result.failed[0].error.retry, false);
  assert.equal((await store.getRide("bad")).status, "rejected");
  assert.equal((await store.samples("bad")).length, 20);
  assert.deepEqual(await recorder.finished(1), []);
});

test("only the user's own rides are sent", async () => {
  const store = new MemoryStore();
  const recorder = new RideRecorder(store);
  await finishedRide(store, "theirs", { userId: 2 });
  const fetch = fakeFetch();
  const result = await uploadPending(recorder, 1, fetch);
  assert.equal(fetch.calls.length, 0);
  assert.deepEqual(result.uploaded, []);
});
