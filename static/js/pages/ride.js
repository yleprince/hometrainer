// Ride screen: the trainer's power moves the rider's avatar along their journey, and
// the route's grade (× their trainer difficulty, plus the gear picked on screen or by
// auto-shift) goes back to the trainer in SIM mode.
// Every second of riding is recorded on the device (recorder.js); an unfinished ride is
// offered again after a reload. A finished ride is uploaded, or kept on the device and
// uploaded the next time this page opens.
import { formatClock } from "../format.js";
import { COLORS, addEndpoints, createMap, latLngs } from "../map.js";
import { ElevationProfile } from "../journey/profile.js";
import { FtmsTrainer } from "../ble/ftms.js";
import { ScreenWakeLock } from "../ble/wake-lock.js";
import { totalMassKg } from "../ride/physics.js";
import { Route } from "../ride/route.js";
import { RideRecorder } from "../ride/recorder.js";
import { MAX_TICK_S, RideSession } from "../ride/session.js";
import { GradeSender, trainerGrade } from "../ride/sim.js";
import { AutoShift, MAX_GEAR, MIN_GEAR, gearOffsetPercent, shiftGear } from "../ride/gears.js";
import { deviceStore } from "../ride/store.js";
import { uploadPending, uploadRide } from "../ride/upload.js";

const TICK_MS = 1000;
/** Trainer data older than this counts as no power. */
const STALE_DATA_MS = 3000;
/** The elevation strip shows this much of the road behind and ahead. */
const PROFILE_BEHIND_M = 1000;
const PROFILE_AHEAD_M = 4000;
const FOLLOW_ZOOM = 15;

const root = document.getElementById("ride");
const $ = (selector) => root.querySelector(selector);
const picker = $("[data-journey]");
const connectBtn = $("[data-connect]");
const reconnectBtn = $("[data-reconnect]");
const recenterBtn = $("[data-recenter]");
const pauseBtn = $("[data-pause]");
const resumeBtn = $("[data-resume]");
const finishBtn = $("[data-finish]");
const againLink = $("[data-again]");
const retryBtn = $("[data-retry]");
const viewLink = $("[data-view]");
const gearInput = $("[data-gear]");
const gearDownBtn = $("[data-gear-down]");
const gearUpBtn = $("[data-gear-up]");
const autoShiftBtn = $("[data-auto-shift]");
const userId = Number(root.dataset.userId);

const difficulty = parseFloat(root.dataset.difficulty);
const massKg = totalMassKg(
  root.dataset.riderKg ? parseFloat(root.dataset.riderKg) : null,
  parseFloat(root.dataset.bikeKg),
);

// The attribution is in the bottom panel (the control would sit under it).
const map = createMap($("[data-map]"), { zoomControl: false, attributionControl: false });
map.setView([46.6, 2.4], 6);
const layers = L.layerGroup().addTo(map);

let follow = true;
map.on("dragstart", () => {
  follow = false;
  recenterBtn.classList.remove("hidden");
});
recenterBtn.addEventListener("click", () => {
  follow = true;
  recenterBtn.classList.add("hidden");
  if (session) centerOn(avatar.getLatLng(), Math.max(map.getZoom(), FOLLOW_ZOOM), false);
});

/** Centres `latLng` in the part of the map between the top and bottom overlays. */
function centerOn(latLng, zoom = map.getZoom(), animate = true) {
  const top = $("[data-top]").offsetHeight;
  const bottom = $("[data-bottom]").offsetHeight;
  const point = map.project(latLng, zoom).add([0, (bottom - top) / 2]);
  const target = map.unproject(point, zoom);
  if (animate && zoom === map.getZoom()) map.panTo(target, { animate: true, duration: 0.8 });
  else map.setView(target, zoom, { animate: false });
}

function setMessage(text, kind = "") {
  const el = $("[data-message]");
  if (!el) return;
  el.textContent = text;
  el.classList.toggle("text-error", kind === "error");
  el.classList.toggle("text-success", kind === "ok");
}


// ---- Journey -----------------------------------------------------------------------

let route = null;
let session = null;
let profile = null;
let doneLine = null;
let avatar = null;
let announcedFinish = false;

function avatarIcon() {
  const el = document.createElement("div");
  el.className =
    "size-9 rounded-full bg-orange-500 text-white grid place-items-center text-xs font-bold border-2 border-white shadow-lg";
  el.textContent = root.dataset.initials || "•";
  return L.divIcon({ className: "", html: el, iconSize: [36, 36], iconAnchor: [18, 18] });
}

/**
 * Shows journey `id` with the avatar where the next ride starts, or, for a `recovered`
 * ride, where that ride stopped.
 */
async function loadJourney(id, recovered = null) {
  setMessage("Loading the journey…");
  const routeLoad = Route.load(`/api/journeys/${id}/route`);
  if (recovered) {
    route = await routeLoad;
    const { startM, positionM, movingS } = recovered;
    session = new RideSession({ route, startM, positionM, movingS, massKg });
  } else {
    const position = fetch(`/api/journeys/${id}/position`).then((r) => {
      if (!r.ok) throw new Error("position: HTTP " + r.status);
      return r.json();
    });
    const [loaded, start] = await Promise.all([routeLoad, position]);
    route = loaded;
    session = new RideSession({ route, startM: start.position_m, massKg });
  }
  announcedFinish = session.finished;

  layers.clearLayers();
  L.polyline(latLngs(route.points), { color: COLORS.route, weight: 4, opacity: 0.8 }).addTo(layers);
  addEndpoints(layers, route.points);
  doneLine = L.polyline([], { color: COLORS.done, weight: 6 }).addTo(layers);
  const here = route.at(session.positionM);
  avatar = L.marker([here.lat, here.lon], { icon: avatarIcon(), zIndexOffset: 1000 }).addTo(layers);
  centerOn(L.latLng(here.lat, here.lon), FOLLOW_ZOOM, false);

  // A fresh canvas: the previous profile keeps observing the old one.
  const canvas = $("[data-profile]");
  const fresh = canvas.cloneNode(false);
  canvas.replaceWith(fresh);
  profile = new ElevationProfile(fresh, route.points, { labels: false });

  history.replaceState(null, "", "?journey=" + id);
  render(session.snapshot());
  setMessage(session.finished && !recovered ? "This journey is complete." : "");
}

function render(state) {
  $("[data-speed]").textContent = (state.speedMps * 3.6).toFixed(1);
  $("[data-grade]").textContent = (state.grade > 0.05 ? "+" : "") + state.grade.toFixed(1) + " %";
  $("[data-elevation]").textContent = Math.round(state.ele) + " m";
  $("[data-percent]").textContent = (state.progress * 100).toFixed(1) + " %";
  $("[data-km]").textContent =
    (state.positionM / 1000).toFixed(1) + " / " + (route.totalM / 1000).toFixed(1) + " km";
  $("[data-progress]").value = state.progress;
  $("[data-time]").textContent = formatClock(state.movingS);

  avatar.setLatLng([state.lat, state.lon]);
  doneLine.setLatLngs(route.latLngsBetween(session.startM, state.positionM));
  if (follow) centerOn(L.latLng(state.lat, state.lon));
  profile.setView(state.positionM - PROFILE_BEHIND_M, state.positionM + PROFILE_AHEAD_M);
  profile.setPosition(state.positionM);

  if (state.finished && !announcedFinish && state.coveredM > 0) {
    announcedFinish = true;
    setMessage("Journey complete! 🎉", "ok");
  }
}

// ---- Ride --------------------------------------------------------------------------

const trainer = new FtmsTrainer();
const wakeLock = new ScreenWakeLock();
const gradeSender = new GradeSender();
const recorder = new RideRecorder(deviceStore());

/** "idle" (no ride yet) → "riding" ⇄ "paused" → "done". */
let phase = "idle";
/** A ride recovered after a reload carries on as soon as the trainer is connected. */
let resumeOnConnect = false;
let everConnected = false;
let lastTick = performance.now();
let lastData = { powerW: null, cadenceRpm: null, at: -Infinity };
let gradeInFlight = false;
let gear = 0;
let autoShiftOn = false;
const autoShift = new AutoShift();

const show = (el, visible) => el?.classList.toggle("hidden", !visible);

function updateControls() {
  const connected = trainer.connected;
  const active = phase === "riding" || phase === "paused";
  show(picker, phase === "idle");
  show($("[data-spacer]"), phase !== "idle");
  show(connectBtn, !connected && !everConnected && phase !== "done");
  show(reconnectBtn, !connected && everConnected && phase !== "done");
  show(pauseBtn, phase === "riding");
  show(resumeBtn, phase === "paused");
  show(finishBtn, active);
  show(againLink, phase === "done");
  show($("[data-gears]"), phase !== "done");
}

// ---- Gears -------------------------------------------------------------------------

/** Shows `next` as the current gear; the next sendGrade() tells the trainer. */
function setGear(next) {
  gear = shiftGear(next, 0);
  gearInput.value = String(gear);
  $("[data-gear-value]").textContent = (gear > 0 ? "+" : "") + gear;
  gearDownBtn.disabled = gear <= MIN_GEAR;
  gearUpBtn.disabled = gear >= MAX_GEAR;
}

function setAutoShift(on) {
  autoShiftOn = on;
  autoShift.reset(performance.now());
  autoShiftBtn.classList.toggle("btn-primary", on);
  autoShiftBtn.setAttribute("aria-pressed", String(on));
}

/** A shift by hand takes over from auto-shift, and reaches the trainer right away. */
function manualShift(next) {
  if (autoShiftOn) setAutoShift(false);
  setGear(next);
  if (session && phase === "riding") sendGrade(session.snapshot());
}

if (gearInput) {
  gearInput.min = String(MIN_GEAR);
  gearInput.max = String(MAX_GEAR);
  setGear(0);
  gearInput.addEventListener("input", () => manualShift(Number(gearInput.value)));
  gearDownBtn.addEventListener("click", () => manualShift(gear - 1));
  gearUpBtn.addEventListener("click", () => manualShift(gear + 1));
  autoShiftBtn.addEventListener("click", () => setAutoShift(!autoShiftOn));
}

async function startRide() {
  phase = "riding";
  lastTick = performance.now();
  updateControls();
  try {
    await recorder.start({ userId, journeyId: route.id, startM: session.startM });
  } catch (err) {
    console.error("[ride] cannot record:", err);
    setMessage("This ride can't be saved on this device.", "error");
  }
}

function pauseRide() {
  phase = "paused";
  updateControls();
  setMessage("Paused.");
}

function resumeRide() {
  phase = "riding";
  resumeOnConnect = false;
  lastTick = performance.now();
  updateControls();
  setMessage("");
}

async function finishRide() {
  if (!confirm("Finish this ride?")) return;
  phase = "done";
  updateControls();
  wakeLock.release();
  trainer.disconnect();
  let ride;
  try {
    ride = await recorder.finish();
  } catch (err) {
    console.error("[ride] cannot finish:", err);
    setMessage("The ride could not be saved: " + err.message, "error");
    return;
  }
  if (ride) await upload(ride);
  else setMessage("Too short to keep: the ride was discarded.");
}

/** Uploads the finished ride; on failure it stays on the device. */
async function upload(ride) {
  show(retryBtn, false);
  setMessage("Uploading the ride…");
  try {
    const saved = await uploadRide(recorder, ride);
    const km = (saved.distance_m / 1000).toFixed(1);
    setMessage(`Ride saved: ${km} km in ${formatClock(ride.movingS)}.`, "ok");
    viewLink.href = saved.url;
    show(viewLink, true);
  } catch (err) {
    setMessage(
      "The ride is saved on this device but the upload failed (" + err.message + "). " +
        (err.retry ? "It will be sent the next time you open this page." : ""),
      "error",
    );
    if (err.retry) {
      show(retryBtn, true);
      retryBtn.onclick = () => upload(ride);
    }
  }
}

const STATUS = {
  disconnected: ["Trainer disconnected", "status-error"],
  connecting: ["Connecting…", "status-warning"],
  connected: ["Trainer connected", "status-success"],
};

trainer.addEventListener("status", ({ detail }) => {
  const [text, dot] = detail.state === "disconnected" && (!everConnected || phase === "done")
    ? ["Trainer not connected", "status-neutral"]
    : STATUS[detail.state];
  $("[data-status-text]").textContent = text;
  $("[data-status-dot]").className = "status " + dot;

  if (detail.state === "connected") {
    everConnected = true;
    wakeLock.acquire();
    setMessage("");
    if (phase === "idle") startRide();
    else if (phase === "paused" && resumeOnConnect) resumeRide();
  } else if (detail.state === "disconnected" && everConnected && phase !== "done") {
    reconnectBtn.disabled = false;
    setMessage("The trainer disconnected. Tap Reconnect to carry on.", "error");
  }
  updateControls();
});

trainer.addEventListener("data", ({ detail }) => {
  lastData = { ...detail, at: performance.now() };
  $("[data-power]").textContent = detail.powerW ?? "--";
  $("[data-cadence]").textContent = detail.cadenceRpm !== null ? Math.round(detail.cadenceRpm) : "--";
});

trainer.addEventListener("control", ({ detail }) => {
  if (detail.acquired) gradeSender.reset(); // the trainer needs the grade again
  else setMessage("The trainer refused control: " + detail.error.message, "error");
});

function sendGrade(state) {
  if (!trainer.controlAcquired || gradeInFlight) return;
  const grade = trainerGrade(state.finished ? 0 : state.grade, difficulty, gearOffsetPercent(gear));
  const now = performance.now();
  if (!gradeSender.due(grade, now)) return;
  gradeInFlight = true;
  trainer
    .setSimulation(grade)
    .then(() => gradeSender.sent(grade, now))
    .catch((err) => console.warn("[ride] grade not sent:", err))
    .finally(() => { gradeInFlight = false; });
}

function tick() {
  const now = performance.now();
  const dtS = Math.min((now - lastTick) / 1000, MAX_TICK_S);
  lastTick = now;
  if (phase !== "riding" || !session) return;
  const fresh = trainer.connected && now - lastData.at < STALE_DATA_MS;
  if (!fresh) {
    $("[data-power]").textContent = "--";
    $("[data-cadence]").textContent = "--";
  }
  const state = session.tick(fresh ? lastData.powerW : 0, dtS);
  recorder.record(dtS, {
    powerW: fresh ? lastData.powerW : null,
    cadenceRpm: fresh ? lastData.cadenceRpm : null,
    state,
  });
  render(state);
  if (autoShiftOn) {
    const delta = autoShift.update(fresh ? lastData.cadenceRpm : null, now);
    if (delta !== 0) setGear(gear + delta);
  }
  sendGrade(state);
}
setInterval(tick, TICK_MS);

async function connect(action) {
  try {
    await action();
  } catch (err) {
    console.error("[ride] trainer connection failed:", err);
    // Closing the device picker is not an error worth showing.
    if (err && err.name !== "NotFoundError") setMessage("Connection failed: " + err.message, "error");
  }
}

connectBtn?.addEventListener("click", () => connect(() => trainer.connect()));
reconnectBtn?.addEventListener("click", () => {
  reconnectBtn.disabled = true;
  connect(() => trainer.reconnect()).finally(() => { reconnectBtn.disabled = false; });
});
pauseBtn?.addEventListener("click", pauseRide);
resumeBtn?.addEventListener("click", resumeRide);
finishBtn?.addEventListener("click", finishRide);

// The ride survives a reload, but leaving mid-ride drops the trainer: ask first.
window.addEventListener("beforeunload", (event) => {
  if (phase === "riding") event.preventDefault();
});

// ---- Start -------------------------------------------------------------------------

/** The user's unfinished ride, if any, and whether its journey can be shown. */
async function findUnfinishedRide() {
  try {
    const ride = await recorder.unfinished(userId);
    if (!ride) return null;
    if ([...picker.options].some((o) => Number(o.value) === ride.journeyId)) return ride;
    // Its journey is gone: keep what was recorded, finished.
    recorder.resume(ride);
    await recorder.finish();
  } catch (err) {
    console.error("[ride] cannot read unfinished rides:", err);
  }
  return null;
}

/** Sends rides left on the device by earlier sessions. */
async function uploadEarlierRides() {
  try {
    const { uploaded } = await uploadPending(recorder, userId);
    return uploaded.length;
  } catch (err) {
    console.error("[ride] cannot read rides waiting for upload:", err);
    return 0;
  }
}

async function start() {
  // First, so the next ride starts where the earlier ones ended.
  const uploaded = await uploadEarlierRides();
  const unfinished = await findUnfinishedRide();
  if (unfinished) {
    picker.value = String(unfinished.journeyId);
    await loadJourney(unfinished.journeyId, unfinished);
    recorder.resume(unfinished);
    phase = "paused";
    resumeOnConnect = true;
    const km = ((unfinished.positionM - unfinished.startM) / 1000).toFixed(1);
    setMessage(
      `Unfinished ride recovered (${km} km, ${formatClock(unfinished.movingS)}). ` +
        "Connect the trainer to carry on, or Finish it.",
    );
  } else {
    await loadJourney(picker.value);
    if (uploaded > 0) {
      setMessage(uploaded === 1 ? "An earlier ride was uploaded." : `${uploaded} earlier rides were uploaded.`, "ok");
    }
  }
  updateControls();
}

if (picker) {
  picker.addEventListener("change", () => {
    loadJourney(picker.value).catch((err) => {
      console.error(err);
      setMessage("Could not load this journey.", "error");
    });
  });
  start()
    .then(() => {
      if (!FtmsTrainer.isSupported()) {
        connectBtn.disabled = true;
        setMessage("Web Bluetooth is unavailable here: use Chrome or Edge on Android or a laptop.", "error");
      }
    })
    .catch((err) => {
      console.error(err);
      setMessage("Could not load this journey.", "error");
    });
}
