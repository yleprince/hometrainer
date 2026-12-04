// Journey page: the route on the map and its elevation profile. Hovering the profile
// shows that point on the map. Each of the user's rides is drawn over the stretch it
// covered (click → the ride), linked with the list of rides below the map.
import { COLORS, addEndpoints, createMap, latLngs } from "../map.js";
import { ElevationProfile } from "../journey/profile.js";
import { Route } from "../ride/route.js";

const root = document.getElementById("journey");
const readout = root.querySelector("[data-readout]");

let route;
try {
  route = await Route.load(root.dataset.routeUrl);
} catch (err) {
  readout.textContent = "Could not load the route.";
  throw err;
}
const points = route.points;

const map = createMap(root.querySelector("[data-map]"));
const line = L.polyline(latLngs(points), { color: COLORS.route, weight: 4 }).addTo(map);
map.fitBounds(line.getBounds(), { padding: [20, 20] });

const hoverDot = L.circleMarker([points[0][0], points[0][1]], {
  radius: 6, color: "#fff", weight: 2, fillColor: "#1e293b", fillOpacity: 1,
});

// ---- Rides along the journey ----------------------------------------------------------

// Two tones of the "done" orange, alternating, so neighbouring rides stay apart.
const TONES = [COLORS.done, "#c2410c"];
const WEIGHT = 6;
const items = [...document.querySelectorAll("[data-contribution]")];
const segments = items.map((item, k) => {
  const color = TONES[k % TONES.length];
  item.querySelector("[data-swatch]").style.background = color;
  const startM = parseFloat(item.dataset.startM);
  const endM = parseFloat(item.dataset.endM);
  const when = item.querySelector("time").textContent;
  const segment = L.polyline(route.latLngsBetween(startM, endM), { color, weight: WEIGHT })
    .bindTooltip(`${when} · +${((endM - startM) / 1000).toFixed(1)} km`, { sticky: true })
    .on("click", () => { location.href = item.dataset.url; })
    .on("mouseover", () => highlight(k, true))
    .on("mouseout", () => highlight(k, false))
    .addTo(map);
  for (const [type, on] of [["mouseenter", true], ["mouseleave", false], ["focusin", true], ["focusout", false]]) {
    item.addEventListener(type, () => highlight(k, on));
  }
  return segment;
});

function highlight(k, on) {
  segments[k].setStyle({ weight: on ? WEIGHT + 4 : WEIGHT });
  if (on) segments[k].bringToFront();
  items[k].firstElementChild.toggleAttribute("data-highlight", on);
}

addEndpoints(map, points); // over the rides

// Where the next ride starts.
const doneM = parseFloat(root.dataset.doneM) || 0;
if (doneM > 0 && doneM < route.totalM) {
  const here = route.at(doneM);
  L.circleMarker([here.lat, here.lon], {
    radius: 8, color: "#fff", weight: 3, fillColor: COLORS.done, fillOpacity: 1,
  }).bindTooltip(`You are here · ${(doneM / 1000).toFixed(1)} km`).addTo(map);
}

// ---- Elevation profile ---------------------------------------------------------------

const profile = new ElevationProfile(root.querySelector("[data-profile]"), points, {
  onHover(distM) {
    if (distM === null) {
      hoverDot.remove();
      return;
    }
    const p = route.at(distM);
    hoverDot.setLatLng([p.lat, p.lon]).addTo(map);
    readout.textContent =
      (distM / 1000).toFixed(1) + " km · " + Math.round(p.ele) + " m · " +
      (p.grade > 0 ? "+" : "") + p.grade.toFixed(1) + " %";
  },
});
if (doneM > 0) profile.setPosition(doneM);
