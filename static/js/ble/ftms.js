// FTMS (Fitness Machine Service, 0x1826) over Web Bluetooth, ported from the
// prototype (prototype/index.html), where it was confirmed on a real Van Rysel D500:
// Indoor Bike Data notifications, the Fitness Machine Feature readout, and the Control
// Point (request control + start, target power with an adaptive ERG ramp, indoor bike
// simulation).
//
// The pure helpers (parsing, encoding, ERG ramp step, command queue) don't touch
// `navigator`, so they run under `node --test` (tests/js/).

// Web Bluetooth's predefined GATT names resolve to the standard UUIDs.
export const FTMS_SERVICE = "fitness_machine";
const INDOOR_BIKE_DATA_CHARACTERISTIC = "indoor_bike_data";
const CONTROL_POINT_CHARACTERISTIC = "fitness_machine_control_point";
const FITNESS_MACHINE_FEATURE_CHARACTERISTIC = 0x2acc;

// FTMS Control Point op codes (spec 4.16).
export const OPCODE_REQUEST_CONTROL = 0x00;
export const OPCODE_SET_TARGET_POWER = 0x05;
export const OPCODE_START_RESUME = 0x07;
export const OPCODE_SET_INDOOR_BIKE_SIMULATION = 0x11;
export const OPCODE_RESPONSE_CODE = 0x80;
const RESULT_SUCCESS = 0x01;

const RESULT_CODE_LABELS = {
  0x01: "Success",
  0x02: "Op code not supported",
  0x03: "Invalid parameter",
  0x04: "Operation failed",
  0x05: "Control not permitted",
};

// Fitness Machine Feature characteristic (spec 4.3): two little-endian uint32
// bitfields. Bit names in order.
const MACHINE_FEATURE_BITS = [
  "avg speed", "cadence", "total distance", "inclination", "elevation gain",
  "pace", "step count", "resistance level", "stride count", "expended energy",
  "heart rate", "metabolic equivalent", "elapsed time", "remaining time",
  "power", "force on belt", "user data retention",
];
const TARGET_SETTING_BITS = [
  "speed", "inclination", "resistance", "power", "heart rate",
  "expended energy", "step number", "stride number", "distance",
  "training time", "2 HR zones", "3 HR zones", "5 HR zones",
  "indoor bike simulation", "wheel circumference", "spin down", "cadence",
];
const TARGET_BIT_INDOOR_BIKE_SIMULATION = 13;

// Indoor Bike Simulation defaults (op 0x11): typical road-bike values (Zwift-like Cw).
export const SIM_DEFAULTS = { windMps: 0, crr: 0.004, cw: 0.51 };
export const SIM_GRADE_MIN_PERCENT = -10;
export const SIM_GRADE_MAX_PERCENT = 20;

export const CONTROL_COMMAND_TIMEOUT_MS = 4000;

// Adaptive ERG ramp tuning. The D500's own ERG loop will demand huge torque to hit a
// target power at near-zero cadence (the "impossible to start pedaling" feeling), so the
// requested target is walked gently toward the goal instead. Feel-tuned, not derived.
export const ERG_RAMP_TICK_MS = 1000;
export const ERG_RAMP_MAX_STEP_W = 10;
export const ERG_RAMP_DEADBAND_W = 5;

function clamp(value, min, max) {
  return Math.min(max, Math.max(min, value));
}

export function resultCodeLabel(resultCode) {
  return RESULT_CODE_LABELS[resultCode] || "Unknown result code 0x" + resultCode.toString(16);
}

/**
 * Parses an Indoor Bike Data payload (spec 4.9.1): a 16-bit flags field followed by the
 * fields those flags announce, in order. Unused fields are still walked over to keep the
 * offset right. The D500 sends speed, cadence and power.
 */
export function parseIndoorBikeData(dataView) {
  let offset = 0;
  const flags = dataView.getUint16(offset, true);
  offset += 2;
  const has = (bit) => (flags & (1 << bit)) !== 0;

  const result = { flags, speedKmh: null, cadenceRpm: null, powerW: null, totalDistanceM: null };

  // Bit 0 ("More Data") is inverted: 0 means Instantaneous Speed IS present.
  if (!has(0)) {
    result.speedKmh = dataView.getUint16(offset, true) * 0.01;
    offset += 2;
  }
  if (has(1)) offset += 2; // Average Speed
  if (has(2)) {
    result.cadenceRpm = dataView.getUint16(offset, true) * 0.5;
    offset += 2;
  }
  if (has(3)) offset += 2; // Average Cadence
  if (has(4)) {
    // 24-bit little-endian, no native DataView getter.
    result.totalDistanceM =
      dataView.getUint8(offset) |
      (dataView.getUint8(offset + 1) << 8) |
      (dataView.getUint8(offset + 2) << 16);
    offset += 3;
  }
  if (has(5)) offset += 2; // Resistance Level
  if (has(6)) {
    result.powerW = dataView.getInt16(offset, true);
    offset += 2;
  }
  // Average Power (2), Expended Energy (5), Heart Rate (1), Metabolic Equivalent (1),
  // Elapsed Time (2), Remaining Time (2) follow; nothing after them is read.
  return result;
}

function bitNames(bitfield, names) {
  return names.filter((_, bit) => (bitfield & (1 << bit)) !== 0);
}

/** Parses the Fitness Machine Feature characteristic (spec 4.3). */
export function parseFeatures(dataView) {
  const machineBits = dataView.getUint32(0, true);
  const targetBits = dataView.byteLength >= 8 ? dataView.getUint32(4, true) : 0;
  return {
    machineBits,
    targetBits,
    data: bitNames(machineBits, MACHINE_FEATURE_BITS),
    targets: bitNames(targetBits, TARGET_SETTING_BITS),
    simSupported: (targetBits & (1 << TARGET_BIT_INDOOR_BIKE_SIMULATION)) !== 0,
  };
}

/** Op 0x05 payload: target power, sint16 watts. */
export function encodeTargetPower(watts) {
  const bytes = new Uint8Array(2);
  new DataView(bytes.buffer).setInt16(0, Math.round(watts), true);
  return bytes;
}

/**
 * Op 0x11 payload (spec 4.16.2.18): wind speed sint16 (0.001 m/s), grade sint16
 * (0.01 %), Crr uint8 (0.0001), Cw uint8 (0.01 kg/m).
 */
export function encodeSimulation(gradePercent, { windMps, crr, cw } = SIM_DEFAULTS) {
  const bytes = new Uint8Array(6);
  const view = new DataView(bytes.buffer);
  view.setInt16(0, Math.round(windMps * 1000), true);
  view.setInt16(2, Math.round(gradePercent * 100), true);
  view.setUint8(4, Math.round(crr * 10000));
  view.setUint8(5, Math.round(cw * 100));
  return bytes;
}

/**
 * One ERG ramp step: below the goal, nudge the requested target up; above, nudge it
 * down; within the deadband, hold. Never requests more than the goal. Returns the new
 * target, or null when nothing should be sent.
 */
export function nextErgTarget(goalW, appliedW, measuredW) {
  if (goalW === null || appliedW === null || measuredW === null) return null;
  const error = goalW - measuredW;
  if (Math.abs(error) <= ERG_RAMP_DEADBAND_W) return null;
  const step = clamp(error, -ERG_RAMP_MAX_STEP_W, ERG_RAMP_MAX_STEP_W);
  const next = Math.round(clamp(appliedW + step, 0, goalW));
  return next === appliedW ? null : next;
}

/**
 * The Control Point, one command at a time: each write waits for its 0x80 response
 * indication (or a timeout) before the next queued command is written.
 */
export class ControlPoint {
  /** @param {{writeValueWithResponse(data: Uint8Array): Promise<void>}} characteristic */
  constructor(characteristic, { timeoutMs = CONTROL_COMMAND_TIMEOUT_MS, log = console } = {}) {
    this.characteristic = characteristic;
    this.timeoutMs = timeoutMs;
    this.log = log;
    this.queue = [];
    this.inFlight = null; // { opcode, resolve, reject, timeoutId }
    this.closed = null;
  }

  /** True while a command is written or waiting. */
  get busy() {
    return this.inFlight !== null || this.queue.length > 0;
  }

  /** Queues a command; resolves on a Success response, rejects otherwise. */
  send(opcode, payload = []) {
    if (this.closed) return Promise.reject(new Error(this.closed));
    return new Promise((resolve, reject) => {
      this.queue.push({ opcode, payload, resolve, reject });
      this.pump();
    });
  }

  pump() {
    if (this.inFlight || this.queue.length === 0 || this.closed) return;
    const { opcode, payload, resolve, reject } = this.queue.shift();
    const buffer = new Uint8Array(1 + payload.length);
    buffer[0] = opcode;
    buffer.set(payload, 1);

    const finish = () => {
      clearTimeout(command.timeoutId);
      this.inFlight = null;
      this.pump();
    };
    const command = {
      opcode,
      resolve: (code) => { finish(); resolve(code); },
      reject: (err) => { finish(); reject(err); },
      timeoutId: setTimeout(() => {
        command.reject(new Error("Control point command 0x" + opcode.toString(16) + " timed out"));
      }, this.timeoutMs),
    };
    this.inFlight = command;
    this.characteristic.writeValueWithResponse(buffer).catch((err) => {
      if (this.inFlight === command) command.reject(err);
    });
  }

  /** Feeds a Control Point indication (a DataView). */
  handleIndication(dataView) {
    const responseOpCode = dataView.getUint8(0);
    if (responseOpCode !== OPCODE_RESPONSE_CODE) {
      this.log.warn("[FTMS] Unexpected control point payload, opcode=0x" + responseOpCode.toString(16));
      return;
    }
    const requestOpCode = dataView.getUint8(1);
    const resultCode = dataView.getUint8(2);
    this.log.debug(
      "[FTMS] Control point response: requestOpCode=0x" + requestOpCode.toString(16),
      "result=" + resultCodeLabel(resultCode),
    );
    const command = this.inFlight;
    if (!command || command.opcode !== requestOpCode) return;
    if (resultCode === RESULT_SUCCESS) command.resolve(resultCode);
    else command.reject(new Error(resultCodeLabel(resultCode)));
  }

  /** Rejects the command in flight and everything queued; later sends fail. */
  close(reason = "Disconnected") {
    this.closed = reason;
    const queued = this.queue.splice(0);
    if (this.inFlight) this.inFlight.reject(new Error(reason));
    for (const command of queued) command.reject(new Error(reason));
  }
}

/**
 * A FTMS smart trainer. Events (all `CustomEvent`s):
 * - `status`   detail `{ state: "disconnected" | "connecting" | "connected", name }`
 * - `data`     detail: parsed Indoor Bike Data (see parseIndoorBikeData)
 * - `features` detail: parsed Fitness Machine Feature (see parseFeatures)
 * - `control`  detail `{ acquired: boolean, error?: Error }`
 * - `erg`      detail `{ goalW, appliedW }` while the ERG ramp runs, `{ goalW: null }` when it stops
 */
export class FtmsTrainer extends EventTarget {
  constructor() {
    super();
    this.device = null;
    this.controlPoint = null;
    this.controlAcquired = false;
    this.features = null;
    this.latestPowerW = null;
    this.ergGoalW = null;
    this.ergAppliedW = null;
    this.ergTimer = null;
    this.onDisconnected = this.onDisconnected.bind(this);
  }

  static isSupported() {
    return typeof navigator !== "undefined" && "bluetooth" in navigator;
  }

  get connected() {
    return Boolean(this.device && this.device.gatt.connected);
  }

  get name() {
    return this.device ? this.device.name || "" : "";
  }

  emit(type, detail) {
    this.dispatchEvent(new CustomEvent(type, { detail }));
  }

  /**
   * Asks the user to pick a trainer, then connects. Must run from a user gesture (a
   * click). Rejects with a `NotFoundError` when the user closes the picker.
   */
  async connect() {
    const device = await navigator.bluetooth.requestDevice({ filters: [{ services: [FTMS_SERVICE] }] });
    if (this.device && this.device !== device) {
      this.device.removeEventListener("gattserverdisconnected", this.onDisconnected);
    }
    this.device = device;
    device.addEventListener("gattserverdisconnected", this.onDisconnected);
    await this.open();
  }

  /** Reconnects to the trainer picked earlier (falls back to the picker). */
  async reconnect() {
    if (!this.device) return this.connect();
    await this.open();
  }

  disconnect() {
    if (this.connected) this.device.gatt.disconnect();
  }

  async open() {
    this.emit("status", { state: "connecting", name: this.name });
    try {
      const server = await this.device.gatt.connect();
      const service = await server.getPrimaryService(FTMS_SERVICE);

      const bikeData = await service.getCharacteristic(INDOOR_BIKE_DATA_CHARACTERISTIC);
      bikeData.addEventListener("characteristicvaluechanged", (event) => {
        const data = parseIndoorBikeData(event.target.value);
        this.latestPowerW = data.powerW;
        this.emit("data", data);
      });
      await bikeData.startNotifications();

      const cpCharacteristic = await service.getCharacteristic(CONTROL_POINT_CHARACTERISTIC);
      const controlPoint = new ControlPoint(cpCharacteristic);
      cpCharacteristic.addEventListener("characteristicvaluechanged", (event) => {
        controlPoint.handleIndication(event.target.value);
      });
      await cpCharacteristic.startNotifications();
      this.controlPoint = controlPoint;
    } catch (err) {
      this.emit("status", { state: "disconnected", name: this.name });
      throw err;
    }
    this.emit("status", { state: "connected", name: this.name });

    // Diagnostic only: a missing SIM bit doesn't stop anyone from trying 0x11.
    try {
      const server = this.device.gatt;
      const service = await server.getPrimaryService(FTMS_SERVICE);
      const characteristic = await service.getCharacteristic(FITNESS_MACHINE_FEATURE_CHARACTERISTIC);
      this.features = parseFeatures(await characteristic.readValue());
      console.log("[FTMS] Features", this.features);
      this.emit("features", this.features);
    } catch (err) {
      console.error("[FTMS] Failed to read Fitness Machine Feature:", err);
    }

    await this.acquireControl().catch(() => {});
  }

  /**
   * Request Control (0x00) then Start/Resume (0x07): the D500 accepts targets only
   * after both, once per connection.
   */
  async acquireControl() {
    this.controlAcquired = false;
    try {
      await this.command(OPCODE_REQUEST_CONTROL);
      await this.command(OPCODE_START_RESUME);
      this.controlAcquired = true;
      this.emit("control", { acquired: true });
    } catch (err) {
      console.error("[FTMS] Failed to acquire control:", err);
      this.emit("control", { acquired: false, error: err });
      throw err;
    }
  }

  command(opcode, payload) {
    if (!this.controlPoint) return Promise.reject(new Error("Control point not available"));
    return this.controlPoint.send(opcode, payload);
  }

  /** Sends one target power (no ramp). */
  setTargetPower(watts) {
    return this.command(OPCODE_SET_TARGET_POWER, encodeTargetPower(watts));
  }

  /**
   * ERG mode with the adaptive ramp: starts from the current power (or 50 W) and walks
   * the target toward `goalW` every second. Calling it again changes the goal.
   */
  async setErgGoal(goalW) {
    this.ergGoalW = goalW;
    if (this.ergTimer !== null) {
      this.emit("erg", { goalW, appliedW: this.ergAppliedW });
      return;
    }
    const startW = this.latestPowerW !== null
      ? clamp(Math.round(this.latestPowerW), 0, goalW)
      : Math.min(goalW, 50);
    this.ergAppliedW = startW;
    this.emit("erg", { goalW, appliedW: startW });
    try {
      await this.setTargetPower(startW);
    } catch (err) {
      this.stopErg();
      throw err;
    }
    // stopErg() may have run while the first target was being sent.
    if (this.ergGoalW !== null && this.ergTimer === null) {
      this.ergTimer = setInterval(() => this.ergTick(), ERG_RAMP_TICK_MS);
    }
  }

  ergTick() {
    if (!this.controlPoint || this.controlPoint.busy) return;
    const next = nextErgTarget(this.ergGoalW, this.ergAppliedW, this.latestPowerW);
    if (next === null) return;
    this.ergAppliedW = next;
    this.setTargetPower(next)
      .then(() => this.emit("erg", { goalW: this.ergGoalW, appliedW: next }))
      .catch((err) => console.error("[FTMS] Ramp step failed:", err));
  }

  stopErg() {
    if (this.ergTimer !== null) clearInterval(this.ergTimer);
    const wasRunning = this.ergGoalW !== null;
    this.ergTimer = null;
    this.ergGoalW = null;
    this.ergAppliedW = null;
    if (wasRunning) this.emit("erg", { goalW: null, appliedW: null });
  }

  /**
   * SIM mode (op 0x11): the trainer sets resistance from the grade. SIM and ERG are
   * mutually exclusive, so a running ERG ramp is stopped first. The grade is clamped to
   * SIM_GRADE_MIN_PERCENT..SIM_GRADE_MAX_PERCENT; the grade sent is returned.
   */
  async setSimulation(gradePercent, params = SIM_DEFAULTS) {
    this.stopErg();
    const grade = clamp(gradePercent, SIM_GRADE_MIN_PERCENT, SIM_GRADE_MAX_PERCENT);
    await this.command(OPCODE_SET_INDOOR_BIKE_SIMULATION, encodeSimulation(grade, params));
    return grade;
  }

  onDisconnected() {
    this.stopErg();
    this.latestPowerW = null;
    this.controlAcquired = false;
    if (this.controlPoint) this.controlPoint.close("Disconnected");
    this.controlPoint = null;
    this.emit("status", { state: "disconnected", name: this.name });
  }
}
