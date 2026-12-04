// One ride: the stretch of the journey it covered on the map, and its power, cadence and
// speed over time as three small charts sharing one time axis (one y-axis each).
import { COLORS, createMap, latLngs } from "../map.js";
import { Route } from "../ride/route.js";
import { formatClock } from "../format.js";

const root = document.getElementById("ride-detail");

// ---- Map ---------------------------------------------------------------------------

async function drawMap() {
  const container = root.querySelector("[data-map]");
  if (!container || !root.dataset.routeUrl) return;
  let route;
  try {
    route = await Route.load(root.dataset.routeUrl);
  } catch (err) {
    console.error(err);
    container.parentElement.classList.add("hidden");
    return;
  }
  const startM = parseFloat(root.dataset.startM);
  const endM = parseFloat(root.dataset.endM);
  const map = createMap(container);
  const whole = L.polyline(latLngs(route.points), { color: COLORS.route, weight: 3, opacity: 0.5 })
    .addTo(map);
  if (endM - startM < 1) {
    // The journey was already complete: nothing to highlight.
    map.fitBounds(whole.getBounds(), { padding: [20, 20] });
    return;
  }
  const covered = L.polyline(route.latLngsBetween(startM, endM), { color: COLORS.done, weight: 6 })
    .addTo(map);
  const dot = (distM, color, title) => {
    const p = route.at(distM);
    L.circleMarker([p.lat, p.lon], {
      radius: 7, color: "#fff", weight: 2, fillColor: color, fillOpacity: 1,
    }).bindTooltip(title).addTo(map);
  };
  dot(startM, COLORS.start, `Start · ${(startM / 1000).toFixed(1)} km`);
  dot(endM, COLORS.finish, `End · ${(endM / 1000).toFixed(1)} km`);
  map.fitBounds(covered.getBounds(), { padding: [24, 24] });
}

// ---- Charts ------------------------------------------------------------------------

// Categorical slots 1-3 of the reference palette, stepped for each surface.
const SERIES = [
  { key: "power", title: "Power", unit: "W", light: "#257de0", dark: "#338ced" },
  { key: "cadence", title: "Cadence", unit: "rpm", light: "#f47230", dark: "#e76624" },
  { key: "speed_kmh", title: "Speed", unit: "km/h", light: "#00b894", dark: "#00a888" },
];
const darkScheme = window.matchMedia("(prefers-color-scheme: dark)");

function chartOptions(data, height) {
  const dark = darkScheme.matches;
  const style = getComputedStyle(root);
  const text = style.color;
  const muted = dark ? "rgba(239,239,239,0.6)" : "rgba(25,25,25,0.6)";
  const grid = dark ? "rgba(255,255,255,0.08)" : "rgba(0,0,0,0.08)";
  const panel = height / SERIES.length;
  const lastT = data.t[data.t.length - 1];

  const value = (key, i) => {
    const v = data[key][i];
    if (v === null || v === undefined) return "–";
    return key === "speed_kmh" ? v.toFixed(1) : Math.round(v);
  };

  return {
    backgroundColor: "transparent",
    animation: false,
    aria: { enabled: true },
    textStyle: { fontFamily: "inherit", color: text },
    title: SERIES.map((s, i) => ({
      text: `${s.title} (${s.unit})`,
      left: 4,
      top: i * panel,
      textStyle: { fontSize: 13, fontWeight: 600, color: text },
    })),
    grid: SERIES.map((_, i) => ({
      left: 44, right: 12, top: i * panel + 26, height: panel - 50,
    })),
    xAxis: SERIES.map((_, i) => ({
      type: "value",
      gridIndex: i,
      min: 0,
      max: lastT,
      axisLine: { lineStyle: { color: grid } },
      axisTick: { show: false },
      splitLine: { show: false },
      axisLabel: { show: i === SERIES.length - 1, color: muted, formatter: formatClock },
    })),
    yAxis: SERIES.map((_, i) => ({
      type: "value",
      gridIndex: i,
      min: 0,
      splitNumber: 3,
      axisLabel: { color: muted },
      splitLine: { lineStyle: { color: grid } },
    })),
    axisPointer: { link: [{ xAxisIndex: "all" }], lineStyle: { color: muted } },
    tooltip: {
      trigger: "axis",
      confine: true,
      backgroundColor: dark ? "#191919" : "#ffffff",
      borderColor: grid,
      textStyle: { color: text },
      formatter(params) {
        const i = params[0]?.dataIndex;
        if (i === undefined) return "";
        const rows = SERIES.map((s) => {
          const swatch = `<span style="display:inline-block;width:10px;height:2px;margin-right:6px;vertical-align:middle;background:${dark ? s.dark : s.light}"></span>`;
          return `<div>${swatch}${s.title} <b>${value(s.key, i)}</b> ${s.unit}</div>`;
        });
        return `<div style="opacity:.7">${formatClock(data.t[i])}</div>${rows.join("")}`;
      },
    },
    series: SERIES.map((s, i) => ({
      name: s.title,
      type: "line",
      xAxisIndex: i,
      yAxisIndex: i,
      data: data.t.map((t, k) => [t, data[s.key][k]]),
      showSymbol: false,
      connectNulls: false,
      sampling: "lttb",
      lineStyle: { width: 2, color: dark ? s.dark : s.light },
      itemStyle: { color: dark ? s.dark : s.light },
      emphasis: { disabled: true },
    })),
  };
}

async function drawCharts() {
  const container = root.querySelector("[data-charts]");
  const message = root.querySelector("[data-charts-message]");
  let data;
  try {
    const response = await fetch(root.dataset.samplesUrl);
    if (!response.ok) throw new Error("samples: HTTP " + response.status);
    data = await response.json();
  } catch (err) {
    console.error(err);
    container.classList.add("hidden");
    message.textContent = "Could not load the ride's data.";
    return;
  }
  if (data.t.length === 0) {
    container.classList.add("hidden");
    message.textContent = "This ride has no recorded data.";
    return;
  }
  const chart = echarts.init(container, null, { renderer: "canvas" });
  const draw = () => chart.setOption(chartOptions(data, container.clientHeight), true);
  draw();
  new ResizeObserver(() => {
    chart.resize();
    draw();
  }).observe(container);
  darkScheme.addEventListener("change", draw);
}

drawMap();
drawCharts();
