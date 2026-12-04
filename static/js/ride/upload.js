// Sends finished rides to the server (POST /api/rides). A ride leaves the device only once
// the server has it; a failed upload is tried again the next time the ride page opens.
// The ride id is the server's key, so trying again never stores a ride twice.

/** The upload body: samples as compact `[t, power, cadence, speed_kmh, dist_m, grade]`. */
export function uploadBody(ride, samples) {
  return {
    id: ride.id,
    kind: ride.kind,
    journey_id: ride.journeyId ?? null,
    started_at: Math.floor(ride.startedAt / 1000),
    samples: samples.map((s) => [s.t, s.power, s.cadence, s.speed_kmh, s.dist_m, s.grade]),
  };
}

export class UploadError extends Error {
  /** @param {boolean} retry false when the server refused the ride itself */
  constructor(message, retry) {
    super(message);
    this.name = "UploadError";
    this.retry = retry;
  }
}

/**
 * Uploads one finished ride and removes it from the device. Resolves with the server's
 * answer `{ id, url, distance_m, journey_id, start_m, end_m, created }`.
 * A ride the server refuses (4xx other than 401) is marked "rejected" so it isn't sent
 * again and again; it stays on the device.
 */
export async function uploadRide(recorder, ride, fetchImpl = fetch) {
  const samples = await recorder.samples(ride.id);
  let response;
  try {
    response = await fetchImpl("/api/rides", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify(uploadBody(ride, samples)),
    });
  } catch (err) {
    throw new UploadError("offline or server unreachable (" + err.message + ")", true);
  }
  if (response.status === 401) throw new UploadError("you are logged out", true);
  if (!response.ok) {
    const text = await response.text().catch(() => "");
    const retry = response.status >= 500 || response.status === 408 || response.status === 429;
    if (!retry) await recorder.reject(ride, text);
    throw new UploadError(`HTTP ${response.status} ${text}`.trim(), retry);
  }
  const result = await response.json().catch(() => null);
  if (result?.id !== ride.id) throw new UploadError("unexpected answer from the server", true);
  await recorder.remove(ride.id);
  return result;
}

/** Uploads the user's finished rides still on the device, oldest first. */
export async function uploadPending(recorder, userId, fetchImpl = fetch) {
  const uploaded = [];
  const failed = [];
  for (const ride of await recorder.finished(userId)) {
    try {
      uploaded.push(await uploadRide(recorder, ride, fetchImpl));
    } catch (err) {
      console.warn("[upload] ride", ride.id, "not uploaded:", err);
      failed.push({ ride, error: err });
      if (err.retry) break; // the server is unreachable: the others would fail too
    }
  }
  return { uploaded, failed };
}
