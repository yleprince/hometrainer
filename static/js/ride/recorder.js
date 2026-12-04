// Records a ride on the device (spec §2): one sample per second of riding, written to
// IndexedDB with the ride's state, so a reload or a crash loses at most a second and the
// ride can be picked up again. Paused time is not recorded.
//
// A ride: { id, userId, journeyId, kind, startedAt (ms), startM, status, elapsedS,
//           positionM, movingS, updatedAt, finishedAt? }
//   status: "recording" (unfinished, can be resumed) → "finished" (waiting for upload),
//   or "rejected" (the server refused it: kept, not sent again).
// A sample: { rideId, t, power, cadence, speed_kmh, dist_m, grade }
//   t: seconds of riding since the start (1, 2, …); dist_m: metres covered in this ride.

/** A finished ride shorter than this, or that covered no distance, is dropped. */
export const MIN_RIDE_S = 10;

/** A random ride id (the server keeps it, so uploading twice stores the ride once). */
export function newRideId() {
  return crypto.randomUUID();
}

const round = (value, decimals) => {
  if (value === null || value === undefined || !Number.isFinite(value)) return null;
  const f = 10 ** decimals;
  return Math.round(value * f) / f;
};

export class RideRecorder {
  /** @param {import("./store.js").IdbStore | import("./store.js").MemoryStore} store */
  constructor(store) {
    this.store = store;
    this.ride = null;
    // Writes go one after the other, so finish() sees every sample.
    this.writes = Promise.resolve();
  }

  get recording() {
    return this.ride !== null && this.ride.status === "recording";
  }

  /** Starts recording a new ride at `startM` metres along the journey. */
  async start({ userId, journeyId, startM, kind = "sim", now = Date.now(), id = newRideId() }) {
    this.ride = {
      id,
      userId,
      journeyId,
      kind,
      startedAt: now,
      startM,
      status: "recording",
      elapsedS: 0,
      positionM: startM,
      movingS: 0,
      updatedAt: now,
    };
    await this.store.putRide({ ...this.ride });
    return this.ride;
  }

  /** Carries on recording a ride found by unfinished(). */
  resume(ride) {
    this.ride = { ...ride, status: "recording" };
    return this.ride;
  }

  /**
   * The user's newest unfinished ride, or null. Older unfinished ones (there shouldn't be
   * any) are finished so they get uploaded.
   */
  async unfinished(userId, now = Date.now()) {
    const rides = (await this.store.rides())
      .filter((r) => r.userId === userId && r.status === "recording")
      .sort((a, b) => b.updatedAt - a.updatedAt);
    for (const old of rides.slice(1)) {
      await this.store.putRide({ ...old, status: "finished", finishedAt: now });
    }
    return rides[0] ?? null;
  }

  /** The user's finished rides that are still on the device, oldest first. */
  async finished(userId) {
    return (await this.store.rides())
      .filter((r) => r.userId === userId && r.status === "finished")
      .sort((a, b) => a.startedAt - b.startedAt);
  }

  /**
   * Records `dtS` seconds of riding that ended in `state` (a RideSession snapshot).
   * Returns the write's promise; errors are logged, not thrown.
   */
  record(dtS, { powerW, cadenceRpm, state }) {
    if (!this.recording) return this.writes;
    const ride = this.ride;
    ride.elapsedS += Math.max(0, dtS);
    ride.positionM = state.positionM;
    ride.movingS = state.movingS;
    ride.updatedAt = Date.now();
    const sample = {
      rideId: ride.id,
      t: Math.max(1, Math.round(ride.elapsedS)),
      power: powerW === null || powerW === undefined ? null : Math.max(0, Math.round(powerW)),
      cadence: round(cadenceRpm, 1),
      speed_kmh: round(state.speedMps * 3.6, 2),
      dist_m: round(state.positionM - ride.startM, 1),
      grade: round(state.grade, 2),
    };
    const snapshot = { ...ride };
    this.writes = this.writes
      .then(() => this.store.save(snapshot, sample))
      .catch((err) => console.error("[recorder] sample not saved:", err));
    return this.writes;
  }

  /**
   * Ends the ride. Returns the finished ride, or null when it was too short to keep
   * (it is then deleted).
   */
  async finish(now = Date.now()) {
    if (!this.ride) return null;
    await this.writes;
    const ride = { ...this.ride, status: "finished", finishedAt: now };
    this.ride = null;
    if (ride.elapsedS < MIN_RIDE_S || ride.positionM - ride.startM < 1) {
      await this.store.deleteRide(ride.id);
      return null;
    }
    await this.store.putRide(ride);
    return ride;
  }

  /** Drops the current ride and its samples. */
  async discard() {
    if (!this.ride) return;
    await this.writes;
    const { id } = this.ride;
    this.ride = null;
    await this.store.deleteRide(id);
  }

  /** Keeps a ride the server refused on the device, without sending it again. */
  reject(ride, error) {
    return this.store.putRide({ ...ride, status: "rejected", error });
  }

  samples(rideId) {
    return this.store.samples(rideId);
  }

  remove(rideId) {
    return this.store.deleteRide(rideId);
  }
}
