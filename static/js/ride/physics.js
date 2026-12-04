// Virtual speed from the rider's power and the route's real grade (spec §4): kinetic
// energy is integrated, so speed changes smoothly instead of jumping.
//
//   P_net = P·η − (Crr·m·g·cosθ + m·g·sinθ + ½·ρ·CdA·v²)·v
//   ½·m·v² += P_net·dt
//
// The resisting power uses max(v, V_MIN_MPS): at a standstill a descent still gets
// rolling and a climb without pedalling stays put.

export const DEFAULTS = Object.freeze({
  efficiency: 0.97, // drivetrain η
  crr: 0.004,       // rolling resistance coefficient
  cdaM2: 0.32,      // drag area CdA
  rhoKgM3: 1.2,     // air density ρ
  g: 9.80665,
});

/** Rider weight when the profile has none. */
export const DEFAULT_RIDER_KG = 75;
const V_MIN_MPS = 0.3;
const SUBSTEP_S = 0.25;

/** Rider + bike, in kg (a missing rider weight counts as DEFAULT_RIDER_KG). */
export function totalMassKg(riderKg, bikeKg) {
  return (riderKg ?? DEFAULT_RIDER_KG) + bikeKg;
}

/** Rolling + gravity + air resistance, in newtons (negative on a steep enough descent). */
export function resistingForceN(speedMps, gradePercent, massKg, p = DEFAULTS) {
  const theta = Math.atan(gradePercent / 100);
  const rolling = p.crr * massKg * p.g * Math.cos(theta);
  const gravity = massKg * p.g * Math.sin(theta);
  const air = 0.5 * p.rhoKgM3 * p.cdaM2 * speedMps * speedMps;
  return rolling + gravity + air;
}

/**
 * Advances the speed by `dtS` seconds. Returns the new speed and the distance covered.
 * Negative or missing power counts as 0 W.
 */
export function step(speedMps, powerW, gradePercent, massKg, dtS, p = DEFAULTS) {
  const drive = Math.max(0, powerW || 0) * p.efficiency;
  let v = Math.max(0, speedMps);
  let energy = 0.5 * massKg * v * v;
  let distanceM = 0;
  let left = dtS;
  while (left > 1e-9) {
    const h = Math.min(SUBSTEP_S, left);
    const net = drive - resistingForceN(v, gradePercent, massKg, p) * Math.max(v, V_MIN_MPS);
    energy = Math.max(0, energy + net * h);
    const next = Math.sqrt((2 * energy) / massKg);
    distanceM += ((v + next) / 2) * h;
    v = next;
    left -= h;
  }
  return { speedMps: v, distanceM };
}

/** The speed at which `powerW` holds steady on `gradePercent` (bisection). */
export function steadySpeedMps(powerW, gradePercent, massKg, p = DEFAULTS) {
  const drive = Math.max(0, powerW) * p.efficiency;
  const net = (v) => drive - resistingForceN(v, gradePercent, massKg, p) * v;
  let lo = 0;
  let hi = 40;
  for (let i = 0; i < 60; i++) {
    const mid = (lo + hi) / 2;
    if (net(mid) > 0) lo = mid;
    else hi = mid;
  }
  return lo;
}
