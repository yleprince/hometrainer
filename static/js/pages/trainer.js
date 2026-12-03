// Trainer check page: connect the trainer, watch its data, try SIM and ERG.
import { FtmsTrainer } from "../ble/ftms.js";
import { ScreenWakeLock } from "../ble/wake-lock.js";

const root = document.getElementById("trainer");
const $ = (selector) => root.querySelector(selector);
const connectBtn = $("[data-connect]");
const reconnectBtn = $("[data-reconnect]");
const controls = root.querySelectorAll("[data-sim-form] button, [data-sim-form] input, [data-erg-form] button, [data-erg-form] input");

const trainer = new FtmsTrainer();
const wakeLock = new ScreenWakeLock();

function setText(selector, text, kind = "") {
  const el = $(selector);
  el.textContent = text;
  el.classList.toggle("text-success", kind === "ok");
  el.classList.toggle("text-error", kind === "error");
}

function setControlsEnabled(enabled) {
  controls.forEach((el) => { el.disabled = !enabled; });
}

const STATUS = {
  disconnected: ["Disconnected", "status-neutral"],
  connecting: ["Connecting…", "status-warning"],
  connected: ["Connected", "status-success"],
};

trainer.addEventListener("status", ({ detail }) => {
  const [label, dotClass] = STATUS[detail.state];
  $("[data-status]").textContent = label;
  $("[data-status-dot]").className = "status " + dotClass;
  $("[data-device]").textContent = detail.name;
  connectBtn.disabled = detail.state !== "disconnected";
  reconnectBtn.disabled = detail.state !== "disconnected" || !trainer.device;
  if (detail.state === "connected") wakeLock.acquire();
  if (detail.state === "disconnected") {
    setControlsEnabled(false);
    for (const key of ["power", "cadence", "speed"]) $(`[data-${key}]`).textContent = "--";
    setText("[data-sim-status]", "");
    setText("[data-erg-status]", "");
  }
});

trainer.addEventListener("data", ({ detail }) => {
  $("[data-power]").textContent = detail.powerW ?? "--";
  $("[data-cadence]").textContent = detail.cadenceRpm !== null ? Math.round(detail.cadenceRpm) : "--";
  $("[data-speed]").textContent = detail.speedKmh !== null ? detail.speedKmh.toFixed(1) : "--";
});

trainer.addEventListener("features", ({ detail }) => {
  setText(
    "[data-features]",
    "SIM mode " + (detail.simSupported ? "advertised ✓" : "NOT advertised") +
      " · targets: " + (detail.targets.join(", ") || "none") +
      " · data: " + (detail.data.join(", ") || "none"),
    detail.simSupported ? "ok" : "error",
  );
});

trainer.addEventListener("control", ({ detail }) => {
  setControlsEnabled(detail.acquired);
  if (detail.acquired) setText("[data-erg-status]", "Control acquired", "ok");
  else setText("[data-erg-status]", "Could not acquire control: " + detail.error.message, "error");
});

trainer.addEventListener("erg", ({ detail }) => {
  if (detail.goalW === null) return;
  const done = detail.appliedW === detail.goalW;
  setText(
    "[data-erg-status]",
    done ? "ERG target: " + detail.goalW + " W" : "Ramping to " + detail.goalW + " W (now " + detail.appliedW + " W)…",
    done ? "ok" : "",
  );
});

wakeLock.addEventListener("change", ({ detail }) => {
  if (detail.error) setText("[data-wake-lock]", "Screen wake lock failed: " + detail.error.message, "error");
  else setText("[data-wake-lock]", detail.held ? "Screen kept awake" : "Screen wake lock released", detail.held ? "ok" : "");
});

async function connect(action) {
  try {
    await action();
  } catch (err) {
    console.error("[FTMS] Connect failed:", err);
    // Closing the device picker is not an error worth showing.
    if (err && err.name !== "NotFoundError") alert("Connection failed: " + err.message);
  }
}

connectBtn.addEventListener("click", () => connect(() => trainer.connect()));
reconnectBtn.addEventListener("click", () => connect(() => trainer.reconnect()));

async function sendGrade(grade) {
  if (!Number.isFinite(grade)) {
    setText("[data-sim-status]", "Enter a valid grade", "error");
    return;
  }
  if (trainer.ergGoalW !== null) setText("[data-erg-status]", "ERG off (SIM mode)");
  setText("[data-sim-status]", "Sending grade " + grade + " %…");
  try {
    const sent = await trainer.setSimulation(grade);
    $("[data-grade-input]").value = sent;
    setText("[data-sim-status]", "SIM grade " + (sent > 0 ? "+" : "") + sent + " % accepted", "ok");
  } catch (err) {
    console.error("[FTMS] Set Indoor Bike Simulation failed:", err);
    setText("[data-sim-status]", "SIM failed: " + err.message, "error");
  }
}

root.querySelectorAll("[data-grade]").forEach((btn) => {
  btn.addEventListener("click", () => sendGrade(parseFloat(btn.dataset.grade)));
});
$("[data-sim-form]").addEventListener("submit", (event) => {
  event.preventDefault();
  sendGrade(parseFloat($("[data-grade-input]").value));
});

$("[data-erg-form]").addEventListener("submit", async (event) => {
  event.preventDefault();
  const watts = parseInt($("[data-erg-input]").value, 10);
  if (!Number.isFinite(watts) || watts < 0) {
    setText("[data-erg-status]", "Enter a valid wattage", "error");
    return;
  }
  setText("[data-sim-status]", ""); // a power target takes the trainer out of SIM mode
  try {
    await trainer.setErgGoal(watts);
  } catch (err) {
    console.error("[FTMS] Initial ERG ramp step failed:", err);
    setText("[data-erg-status]", "Failed: " + err.message, "error");
  }
});

if (!FtmsTrainer.isSupported()) {
  $("[data-status]").textContent = "Web Bluetooth unsupported: use Chrome or Edge";
  connectBtn.disabled = true;
}
