// Ride screen: the trainer's power moves the rider's avatar along their journey, and
// the route's grade (× their trainer difficulty) goes back to the trainer in SIM mode.
import { COLORS, addEndpoints, createMap, latLngs } from "../map.js";
import { ElevationProfile } from "../journey/profile.js";
import { FtmsTrainer } from "../ble/ftms.js";
import { ScreenWakeLock } from "../ble/wake-lock.js";
import { totalMassKg } from "../ride/physics.js";
import { Route } from "../ride/route.js";
import { RideSession } from "../ride/session.js";
import { GradeSender, trainerGrade } from "../ride/sim.js";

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

function formatTime(seconds) {
  const s = Math.floor(seconds);
  const pad = (n) => String(n).padStart(2, "0");
  const h = Math.floor(s / 3600);
  const m = Math.floor((s % 3600) / 60);
  return h > 0 ? `${h}:${pad(m)}:${pad(s % 60)}` : `${m}:${pad(s % 60)}`;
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

async function loadJourney(id) {
  setMessage("Loading the journey…");
  const position = fetch(`/api/journeys/${id}/position`).then((r) => {
    if (!r.ok) throw new Error("position: HTTP " + r.status);
    return r.json();
  });
  const [loaded, start] = await Promise.all([Route.load(`/api/journeys/${id}/route`), position]);
  route = loaded;
  session = new RideSession({ route, startM: start.position_m, massKg });
  announcedFinish = false;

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
  setMessage(session.finished ? "This journey is complete." : "");
}

function render(state) {
  $("[data-speed]").textContent = (state.speedMps * 3.6).toFixed(1);
  $("[data-grade]").textContent = (state.grade > 0.05 ? "+" : "") + state.grade.toFixed(1) + " %";
  $("[data-elevation]").textContent = Math.round(state.ele) + " m";
  $("[data-percent]").textContent = (state.progress * 100).toFixed(1) + " %";
  $("[data-km]").textContent =
    (state.positionM / 1000).toFixed(1) + " / " + (route.totalM / 1000).toFixed(1) + " km";
  $("[data-progress]").value = state.progress;
  $("[data-time]").textContent = formatTime(state.movingS);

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

// ---- Trainer -----------------------------------------------------------------------

const trainer = new FtmsTrainer();
const wakeLock = new ScreenWakeLock();
const gradeSender = new GradeSender();
let riding = false;
let lastTick = 0;
let lastData = { powerW: null, cadenceRpm: null, at: -Infinity };
let gradeInFlight = false;

const STATUS = {
  disconnected: ["Trainer disconnected", "status-error"],
  connecting: ["Connecting…", "status-warning"],
  connected: ["Trainer connected", "status-success"],
};

trainer.addEventListener("status", ({ detail }) => {
  const [text, dot] = detail.state === "disconnected" && !riding
    ? ["Trainer not connected", "status-neutral"]
    : STATUS[detail.state];
  $("[data-status-text]").textContent = text;
  $("[data-status-dot]").className = "status " + dot;

  if (detail.state === "connected") {
    if (!riding) {
      riding = true;
      lastTick = performance.now();
      if (picker) picker.disabled = true;
    }
    connectBtn.classList.add("hidden");
    reconnectBtn.classList.add("hidden");
    wakeLock.acquire();
    setMessage("");
  } else if (detail.state === "disconnected" && riding) {
    reconnectBtn.classList.remove("hidden");
    reconnectBtn.disabled = false;
    setMessage("The trainer disconnected. Tap Reconnect to carry on.", "error");
  }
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
  const grade = state.finished ? 0 : trainerGrade(state.grade, difficulty);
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
  if (!riding || !session) return;
  const now = performance.now();
  const dtS = (now - lastTick) / 1000;
  lastTick = now;
  const fresh = trainer.connected && now - lastData.at < STALE_DATA_MS;
  if (!fresh) {
    $("[data-power]").textContent = "--";
    $("[data-cadence]").textContent = "--";
  }
  const state = session.tick(fresh ? lastData.powerW : 0, dtS);
  render(state);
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

// Rides aren't saved yet: warn before leaving mid-ride.
window.addEventListener("beforeunload", (event) => {
  if (riding && session && session.positionM > session.startM) event.preventDefault();
});

// ---- Start -------------------------------------------------------------------------

if (picker) {
  picker.addEventListener("change", () => {
    loadJourney(picker.value).catch((err) => {
      console.error(err);
      setMessage("Could not load this journey.", "error");
    });
  });
  if (!FtmsTrainer.isSupported()) {
    connectBtn.disabled = true;
    setMessage("Web Bluetooth is unavailable here: use Chrome or Edge on Android or a laptop.", "error");
  }
  loadJourney(picker.value).catch((err) => {
    console.error(err);
    setMessage("Could not load this journey.", "error");
  });
}
