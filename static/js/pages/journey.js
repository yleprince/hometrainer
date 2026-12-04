// Journey page: the route on the map and its elevation profile. Hovering the profile
// shows that point on the map.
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
    const p = route.at(distM);
    hoverDot.setLatLng([p.lat, p.lon]).addTo(map);
    readout.textContent =
      (distM / 1000).toFixed(1) + " km · " + Math.round(p.ele) + " m · " +
      (p.grade > 0 ? "+" : "") + p.grade.toFixed(1) + " %";
  },
});
