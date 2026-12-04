// Where rides are kept on the device until they are uploaded: IndexedDB in the browser,
// an in-memory store in the tests. Both have the same async interface.
//
// A ride is a plain object keyed by `id` (see recorder.js); its samples are keyed by
// `[rideId, t]`, so writing a sample twice for the same second keeps the last one.

const DB_NAME = "hometrainer";
const DB_VERSION = 1;

/** Resolves when an IndexedDB request succeeds. */
function done(request) {
  return new Promise((resolve, reject) => {
    request.onsuccess = () => resolve(request.result);
    request.onerror = () => reject(request.error);
  });
}

/** Resolves when an IndexedDB transaction commits. */
function committed(tx) {
  return new Promise((resolve, reject) => {
    tx.oncomplete = () => resolve();
    tx.onerror = () => reject(tx.error);
    tx.onabort = () => reject(tx.error || new Error("transaction aborted"));
  });
}

/** Every sample key of one ride. */
function sampleRange(rideId) {
  return IDBKeyRange.bound([rideId, -Infinity], [rideId, Infinity]);
}

export class IdbStore {
  static isSupported() {
    return typeof indexedDB !== "undefined";
  }

  constructor() {
    this.db = null;
  }

  async open() {
    if (this.db) return this.db;
    const request = indexedDB.open(DB_NAME, DB_VERSION);
    request.onupgradeneeded = () => {
      const db = request.result;
      db.createObjectStore("rides", { keyPath: "id" });
      db.createObjectStore("samples", { keyPath: ["rideId", "t"] });
    };
    this.db = await done(request);
    return this.db;
  }

  async rides() {
    const db = await this.open();
    return done(db.transaction("rides").objectStore("rides").getAll());
  }

  async getRide(id) {
    const db = await this.open();
    return (await done(db.transaction("rides").objectStore("rides").get(id))) ?? null;
  }

  async putRide(ride) {
    const db = await this.open();
    const tx = db.transaction("rides", "readwrite");
    tx.objectStore("rides").put(ride);
    await committed(tx);
  }

  /** Writes a sample and the ride's new state in one transaction. */
  async save(ride, sample) {
    const db = await this.open();
    const tx = db.transaction(["rides", "samples"], "readwrite");
    tx.objectStore("rides").put(ride);
    tx.objectStore("samples").put(sample);
    await committed(tx);
  }

  /** The ride's samples, in time order. */
  async samples(rideId) {
    const db = await this.open();
    return done(db.transaction("samples").objectStore("samples").getAll(sampleRange(rideId)));
  }

  async deleteRide(id) {
    const db = await this.open();
    const tx = db.transaction(["rides", "samples"], "readwrite");
    tx.objectStore("rides").delete(id);
    tx.objectStore("samples").delete(sampleRange(id));
    await committed(tx);
  }
}

/** Same interface, kept in memory (tests, or a browser without IndexedDB). */
export class MemoryStore {
  constructor() {
    this.rideMap = new Map();
    this.sampleMap = new Map(); // rideId -> Map(t -> sample)
  }

  async rides() {
    return [...this.rideMap.values()].map((r) => structuredClone(r));
  }

  async getRide(id) {
    const ride = this.rideMap.get(id);
    return ride ? structuredClone(ride) : null;
  }

  async putRide(ride) {
    this.rideMap.set(ride.id, structuredClone(ride));
  }

  async save(ride, sample) {
    await this.putRide(ride);
    if (!this.sampleMap.has(ride.id)) this.sampleMap.set(ride.id, new Map());
    this.sampleMap.get(ride.id).set(sample.t, structuredClone(sample));
  }

  async samples(rideId) {
    const samples = this.sampleMap.get(rideId);
    return samples ? [...samples.values()].sort((a, b) => a.t - b.t) : [];
  }

  async deleteRide(id) {
    this.rideMap.delete(id);
    this.sampleMap.delete(id);
  }
}

/** IndexedDB when the browser has it, else memory (the ride then won't survive a reload). */
export function deviceStore() {
  return IdbStore.isSupported() ? new IdbStore() : new MemoryStore();
}
