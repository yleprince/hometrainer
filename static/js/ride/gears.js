// On-screen "gears" for SIM mode: each gear adds GEAR_STEP_PERCENT to the grade the
// trainer is sent (on top of real grade × difficulty), so a harder gear means more
// torque at the same cadence, as a real shift would. The virtual speed still comes
// from the power and the real grade, so riding a harder gear at the same cadence goes
// faster. Not virtual shifting hardware (no Zwift Click/Cog): a slider and two buttons.
//
// AutoShift keeps the cadence near a target: too slow eases one or more gears, too
// fast makes it harder. It shifts at most every few seconds and judges each gear on
// readings taken after the trainer had time to respond.

export const GEAR_STEP_PERCENT = 0.5;
export const MIN_GEAR = -10; // −5 % grade
export const MAX_GEAR = 16;  // +8 % grade

/** The grade offset of `gear`, in %. */
export function gearOffsetPercent(gear) {
  return gear * GEAR_STEP_PERCENT;
}

/** `gear` moved by `delta`, kept within MIN_GEAR..MAX_GEAR. */
export function shiftGear(gear, delta) {
  return Math.min(MAX_GEAR, Math.max(MIN_GEAR, Math.round(gear + delta)));
}

export const AUTO_SHIFT_DEFAULTS = Object.freeze({
  targetRpm: 70,
  /** Within target ± this, the gear holds. */
  deadbandRpm: 4,
  /** Every further RPM_PER_GEAR off the deadband shifts one more gear at once. */
  rpmPerGear: 8,
  maxShift: 3,
  /** Below this the rider is coasting or stopped: hold the gear. */
  pedalingRpm: 30,
  /** Readings this soon after a shift are ignored (the trainer and the legs react). */
  settleMs: 1500,
  /** Readings averaged before deciding. */
  windowMs: 3000,
  minSamples: 3,
});

export class AutoShift {
  constructor(options = {}) {
    this.options = { ...AUTO_SHIFT_DEFAULTS, ...options };
    this.reset(-Infinity);
  }

  /** Starts over: the next shift is judged on readings taken after `nowMs`. */
  reset(nowMs) {
    this.samples = [];
    this.ignoreUntilMs = nowMs + this.options.settleMs;
  }

  /**
   * Feeds one cadence reading (null when there is none) and returns the gear change to
   * make: negative eases, positive makes it harder, 0 holds.
   */
  update(cadenceRpm, nowMs) {
    const o = this.options;
    if (cadenceRpm === null || cadenceRpm === undefined || nowMs < this.ignoreUntilMs) return 0;
    this.samples.push({ atMs: nowMs, rpm: cadenceRpm });
    this.samples = this.samples.filter((s) => s.atMs > nowMs - o.windowMs);
    if (this.samples.length < o.minSamples) return 0;

    const avg = this.samples.reduce((sum, s) => sum + s.rpm, 0) / this.samples.length;
    if (avg < o.pedalingRpm) return 0;
    const error = avg - o.targetRpm;
    if (Math.abs(error) <= o.deadbandRpm) return 0;

    const gears = Math.min(o.maxShift, Math.ceil((Math.abs(error) - o.deadbandRpm) / o.rpmPerGear));
    this.reset(nowMs);
    return Math.sign(error) * gears;
  }
}
