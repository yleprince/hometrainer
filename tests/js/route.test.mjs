import { test } from "node:test";
import assert from "node:assert/strict";

import { Route } from "../../static/js/ride/route.js";

// 25.5 m due north: points at 0, 10, 20 and the end at 25.5 m, climbing 1 m per 10 m.
const route = new Route({
  id: 7,
  name: "Tiny",
  total_m: 25.5,
  points: [
    [48.0, -3.0, 100, 0, 10],
    [48.0001, -3.0, 101, 10, 10],
    [48.0002, -3.0, 102, 20, 5],
    [48.0003, -3.0, 102.55, 25.5, 0],
  ],
});

const close = (a, b) => Math.abs(a - b) < 1e-9;

test("finds the point at or before a distance", () => {
  assert.equal(route.indexAt(0), 0);
  assert.equal(route.indexAt(9.99), 0);
  assert.equal(route.indexAt(10), 1);
  assert.equal(route.indexAt(25), 2);
  assert.equal(route.indexAt(1000), 3);
});

test("interpolates position, elevation and grade", () => {
  const p = route.at(15);
  assert.ok(close(p.lat, 48.00015) && close(p.lon, -3.0));
  assert.ok(close(p.ele, 101.5));
  assert.ok(close(p.grade, 7.5));
  assert.equal(p.distM, 15);

  const late = route.at(22.75); // halfway along the short last segment
  assert.ok(close(late.lat, 48.00025));
  assert.ok(close(late.grade, 2.5));
});

test("clamps to the route", () => {
  assert.deepEqual(route.at(-5), { distM: 0, lat: 48.0, lon: -3.0, ele: 100, grade: 10 });
  const end = route.at(99);
  assert.equal(end.distM, 25.5);
  assert.ok(close(end.lat, 48.0003));
});

test("the covered part of the route", () => {
  assert.deepEqual(
    route.latLngsBetween(5, 21).map(([lat]) => +lat.toFixed(6)),
    [48.00005, 48.0001, 48.0002, 48.000218],
  );
  assert.equal(route.latLngsBetween(10, 10).length, 2, "both ends, even when empty");
  assert.equal(route.latLngsBetween(0, 99).length, 4, "the whole route");
});

test("total distance defaults to the last point", () => {
  assert.equal(new Route({ points: [[0, 0, 0, 0, 0], [0, 0, 0, 42, 0]] }).totalM, 42);
  assert.throws(() => new Route({ points: [] }));
});
