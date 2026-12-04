// A ride along a journey: power in, position out. One tick per second; the virtual
// speed comes from physics.js on the real grade at the rider's position.
import { step } from "./physics.js";

/** Above this speed the ride clock runs (m/s). */
const MOVING_MPS = 0.5;
/** Longer gaps (a throttled tab) are capped so the avatar doesn't leap. */
export const MAX_TICK_S = 2;

export class RideSession {
  /**
   * @param {{route: import("./route.js").Route, startM?: number, massKg: number}} options
   */
  constructor({ route, startM = 0, massKg }) {
    this.route = route;
    this.massKg = massKg;
    this.startM = Math.min(Math.max(startM, 0), route.totalM);
    this.positionM = this.startM;
    this.speedMps = 0;
    this.movingS = 0;
  }

  get finished() {
    return this.positionM >= this.route.totalM;
  }

  /** Advances by `dtS` seconds at `powerW` and returns the new state. */
  tick(powerW, dtS) {
    const dt = Math.min(Math.max(dtS, 0), MAX_TICK_S);
    if (this.finished) {
      this.speedMps = 0;
      return this.snapshot();
    }
    const grade = this.route.at(this.positionM).grade;
    const next = step(this.speedMps, powerW, grade, this.massKg, dt);
    this.speedMps = next.speedMps;
    this.positionM = Math.min(this.positionM + next.distanceM, this.route.totalM);
    if (this.speedMps > MOVING_MPS) this.movingS += dt;
    return this.snapshot();
  }

  snapshot() {
    const here = this.route.at(this.positionM);
    return {
      ...here,
      positionM: this.positionM,
      speedMps: this.speedMps,
      coveredM: this.positionM - this.startM,
      progress: this.positionM / this.route.totalM,
      movingS: this.movingS,
      finished: this.finished,
    };
  }
}
