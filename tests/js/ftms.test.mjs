// `just test-js` (node --test; a developer tool: no package.json, no dependencies)
import { test } from "node:test";
import assert from "node:assert/strict";

import {
  ControlPoint,
  OPCODE_REQUEST_CONTROL,
  OPCODE_SET_TARGET_POWER,
  OPCODE_START_RESUME,
  encodeSimulation,
  encodeTargetPower,
  nextErgTarget,
  parseFeatures,
  parseIndoorBikeData,
} from "../../static/js/ble/ftms.js";

const view = (bytes) => new DataView(Uint8Array.from(bytes).buffer);
const silent = { warn() {}, debug() {} };

test("parses D500 indoor bike data: speed, cadence, power", () => {
  // flags 0x0044: speed (bit 0 clear), cadence (bit 2), power (bit 6).
  // 25.00 km/h = 2500, 90 rpm = 180 half-rpm, 215 W.
  const data = parseIndoorBikeData(view([0x44, 0x00, 0xc4, 0x09, 0xb4, 0x00, 0xd7, 0x00]));
  assert.deepEqual(data, { flags: 0x44, speedKmh: 25, cadenceRpm: 90, powerW: 215, totalDistanceM: null });
});

test("walks over optional fields before power", () => {
  // flags: avg speed (1), cadence (2), avg cadence (3), total distance (4),
  // resistance (5), power (6) = 0x7e.
  const bytes = [
    0x7e, 0x00,
    0x10, 0x27,       // speed 100.00
    0x00, 0x00,       // avg speed
    0x78, 0x00,       // cadence 60
    0x00, 0x00,       // avg cadence
    0x39, 0x30, 0x00, // distance 12345 m
    0x05, 0x00,       // resistance
    0xf6, 0xff,       // power -10 W (sint16)
  ];
  const data = parseIndoorBikeData(view(bytes));
  assert.equal(data.speedKmh, 100);
  assert.equal(data.cadenceRpm, 60);
  assert.equal(data.totalDistanceM, 12345);
  assert.equal(data.powerW, -10);
});

test("no speed when the More Data bit is set", () => {
  const data = parseIndoorBikeData(view([0x41, 0x00, 0x64, 0x00]));
  assert.equal(data.speedKmh, null);
  assert.equal(data.powerW, 100);
});

test("reads what the D500 advertises", () => {
  // Data: avg speed (0), cadence (1), power (14). Targets: resistance (2), power (3),
  // indoor bike simulation (13), spin down (15).
  const machine = (1 << 0) | (1 << 1) | (1 << 14);
  const targets = (1 << 2) | (1 << 3) | (1 << 13) | (1 << 15);
  const bytes = new Uint8Array(8);
  new DataView(bytes.buffer).setUint32(0, machine, true);
  new DataView(bytes.buffer).setUint32(4, targets, true);
  const features = parseFeatures(new DataView(bytes.buffer));
  assert.deepEqual(features.data, ["avg speed", "cadence", "power"]);
  assert.deepEqual(features.targets, ["resistance", "power", "indoor bike simulation", "spin down"]);
  assert.equal(features.simSupported, true);
});

test("encodes control point payloads", () => {
  assert.deepEqual([...encodeTargetPower(250)], [0xfa, 0x00]);
  // wind 0, grade -2.5 % = -250 (0xff06), Crr 0.004 = 40, Cw 0.51 = 51.
  assert.deepEqual([...encodeSimulation(-2.5)], [0x00, 0x00, 0x06, 0xff, 40, 51]);
  assert.deepEqual(
    [...encodeSimulation(4, { windMps: 1.5, crr: 0.005, cw: 0.4 })],
    [0xdc, 0x05, 0x90, 0x01, 50, 40],
  );
});

test("ERG ramp steps toward the goal, at most 10 W, with a deadband", () => {
  assert.equal(nextErgTarget(200, 100, 100), 110);
  assert.equal(nextErgTarget(200, 195, 180), 200, "never above the goal");
  assert.equal(nextErgTarget(200, 200, 197), null, "within the deadband");
  assert.equal(nextErgTarget(200, 200, 260), 190, "above goal: nudge down");
  assert.equal(nextErgTarget(200, 0, 260), null, "already at 0");
  assert.equal(nextErgTarget(null, 100, 100), null);
  assert.equal(nextErgTarget(200, 100, null), null, "no power reading yet");
});

/** A fake control point characteristic: records writes, answers on demand. */
function fakeCharacteristic() {
  return {
    writes: [],
    async writeValueWithResponse(data) {
      this.writes.push([...data]);
    },
  };
}

const response = (opcode, result = 0x01) => view([0x80, opcode, result]);

test("control point sends one command at a time", async () => {
  const characteristic = fakeCharacteristic();
  const cp = new ControlPoint(characteristic, { log: silent });

  const first = cp.send(OPCODE_REQUEST_CONTROL);
  const second = cp.send(OPCODE_START_RESUME);
  const third = cp.send(OPCODE_SET_TARGET_POWER, encodeTargetPower(100));
  await Promise.resolve();
  assert.deepEqual(characteristic.writes, [[0x00]], "the second waits for the first's response");
  assert.equal(cp.busy, true);

  cp.handleIndication(response(OPCODE_START_RESUME));
  assert.equal(characteristic.writes.length, 1, "a response to another op code is ignored");

  cp.handleIndication(response(OPCODE_REQUEST_CONTROL));
  assert.equal(await first, 0x01);
  assert.deepEqual(characteristic.writes, [[0x00], [0x07]]);

  cp.handleIndication(response(OPCODE_START_RESUME, 0x05));
  await assert.rejects(second, /Control not permitted/);
  assert.deepEqual(characteristic.writes.at(-1), [0x05, 100, 0]);

  cp.handleIndication(response(OPCODE_SET_TARGET_POWER));
  await third;
  assert.equal(cp.busy, false);
});

test("control point times out, then carries on", async () => {
  const characteristic = fakeCharacteristic();
  const cp = new ControlPoint(characteristic, { timeoutMs: 20, log: silent });
  const lost = cp.send(OPCODE_REQUEST_CONTROL);
  const next = cp.send(OPCODE_START_RESUME);
  await assert.rejects(lost, /timed out/);
  assert.deepEqual(characteristic.writes, [[0x00], [0x07]]);
  cp.handleIndication(response(OPCODE_START_RESUME));
  await next;
});

test("closing rejects the command in flight and the queue", async () => {
  const cp = new ControlPoint(fakeCharacteristic(), { log: silent });
  const a = cp.send(OPCODE_REQUEST_CONTROL);
  const b = cp.send(OPCODE_START_RESUME);
  cp.close("Disconnected");
  await assert.rejects(a, /Disconnected/);
  await assert.rejects(b, /Disconnected/);
  await assert.rejects(cp.send(OPCODE_START_RESUME), /Disconnected/);
});

test("a failed write rejects and frees the queue", async () => {
  const characteristic = fakeCharacteristic();
  let fail = true;
  characteristic.writeValueWithResponse = async function (data) {
    this.writes.push([...data]);
    if (fail) {
      fail = false;
      throw new Error("GATT operation failed");
    }
  };
  const cp = new ControlPoint(characteristic, { log: silent });
  await assert.rejects(cp.send(OPCODE_REQUEST_CONTROL), /GATT/);
  const next = cp.send(OPCODE_START_RESUME);
  await Promise.resolve();
  cp.handleIndication(response(OPCODE_START_RESUME));
  await next;
  assert.equal(characteristic.writes.length, 2);
});
