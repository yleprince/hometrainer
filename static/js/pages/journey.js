// Journey page: the route on the map and its elevation profile. Hovering the profile
// shows that point on the map.
import { COLORS, addEndpoints, createMap, latLngs } from "../map.js";
import { ElevationProfile, indexAt } from "../journey/profile.js";

const root = document.getElementById("journey");
const readout = root.querySelector("[data-readout]");

const response = await fetch(root.dataset.routeUrl);
if (!response.ok) {
  readout.textContent = "Could not load the route (" + response.status + ").";
  throw new Error("route: HTTP " + response.status);
}
const route = await response.json();
const points = route.points;

const map = createMap(root.querySelector("[data-map]"));
const line = L.polyline(latLngs(points), { color: COLORS.route, weight: 4 }).addTo(map);
map.fitBounds(line.getBounds(), { padding: [20, 20] });
addEndpoints(map, points);

const hoverDot = L.circleMarker([points[0][0], points[0][1]], {
  radius: 6, color: "#fff", weight: 2, fillColor: "#1e293b", fillOpacity: 1,
});

new ElevationProfile(root.querySelector("[data-profile]"), points, {
  onHover(distM) {
    if (distM === null) {
      hoverDot.remove();
      return;
    }
    const p = points[indexAt(points, distM)];
    hoverDot.setLatLng([p[0], p[1]]).addTo(map);
    readout.textContent =
      (distM / 1000).toFixed(1) + " km · " + Math.round(p[2]) + " m · " +
      (p[4] > 0 ? "+" : "") + p[4].toFixed(1) + " %";
  },
});
