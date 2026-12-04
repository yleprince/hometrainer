// Leaflet helpers shared by the journey and ride pages. Leaflet itself is loaded as a
// classic script (templates/leaflet.html) and used through the global `L`.

const OSM_TILES = "https://tile.openstreetmap.org/{z}/{x}/{y}.png";
const OSM_ATTRIBUTION =
  '&copy; <a href="https://www.openstreetmap.org/copyright">OpenStreetMap</a> contributors';

export const COLORS = {
  route: "#2563eb",
  done: "#f97316",
  start: "#16a34a",
  finish: "#dc2626",
};

/** A map with OpenStreetMap tiles. Long routes draw faster on a canvas. */
export function createMap(element, options = {}) {
  const map = L.map(element, { preferCanvas: true, ...options });
  L.tileLayer(OSM_TILES, { maxZoom: 19, attribution: OSM_ATTRIBUTION }).addTo(map);
  return map;
}

/** `[lat, lon]` pairs of route points (`[lat, lon, ele, cum_m, grade]`). */
export function latLngs(points) {
  return points.map((p) => [p[0], p[1]]);
}

/** Start and finish dots, added to a map or a layer group. */
export function addEndpoints(target, points) {
  const dot = (p, color, title) =>
    L.circleMarker([p[0], p[1]], {
      radius: 7, color: "#fff", weight: 2, fillColor: color, fillOpacity: 1,
    }).bindTooltip(title).addTo(target);
  dot(points[0], COLORS.start, "Start");
  dot(points[points.length - 1], COLORS.finish, "Finish");
}
