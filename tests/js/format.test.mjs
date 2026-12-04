import { test } from "node:test";
import assert from "node:assert/strict";

import { formatClock } from "../../static/js/format.js";

test("clock times", () => {
  assert.equal(formatClock(0), "0:00");
  assert.equal(formatClock(65.9), "1:05");
  assert.equal(formatClock(3723), "1:02:03");
  assert.equal(formatClock(-3), "0:00");
});
