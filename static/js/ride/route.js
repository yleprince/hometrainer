// A journey's processed route (GET /api/journeys/{id}/route): look up the position,
// elevation and grade at any distance from the start.
//
// Points are compact arrays [lat, lon, ele_m, cum_m, grade_percent], every 10 m, the
// last one at the very end.

export class Route {
  constructor({ id, name, total_m: totalM, points }) {
    if (!points || points.length === 0) throw new Error("route without points");
    this.id = id;
    this.name = name;
    this.points = points;
    this.totalM = totalM ?? points[points.length - 1][3];
  }

  static async load(url) {
    const response = await fetch(url);
    if (!response.ok) throw new Error("route: HTTP " + response.status);
    return new Route(await response.json());
  }

  /** Index of the last point at or before `distM`. */
  indexAt(distM) {
    const points = this.points;
    let lo = 0;
    let hi = points.length - 1;
    while (lo < hi) {
      const mid = (lo + hi + 1) >> 1;
      if (points[mid][3] <= distM) lo = mid;
      else hi = mid - 1;
    }
    return lo;
  }

  /** Position at `distM` (clamped to the route), interpolated between points. */
  at(distM) {
    const d = Math.min(Math.max(distM, 0), this.totalM);
    const i = this.indexAt(d);
    const a = this.points[i];
    const b = this.points[Math.min(i + 1, this.points.length - 1)];
    const span = b[3] - a[3];
    const t = span > 0 ? (d - a[3]) / span : 0;
    const lerp = (k) => a[k] + (b[k] - a[k]) * t;
    return { distM: d, lat: lerp(0), lon: lerp(1), ele: lerp(2), grade: lerp(4) };
  }

  /** `[lat, lon]` pairs from `fromM` to `toM`, both ends interpolated. */
  latLngsBetween(fromM, toM) {
    const start = this.at(Math.min(fromM, toM));
    const end = this.at(Math.max(fromM, toM));
    const latLngs = [[start.lat, start.lon]];
    for (let i = this.indexAt(start.distM) + 1; i < this.points.length; i++) {
      const p = this.points[i];
      if (p[3] >= end.distM) break;
      latLngs.push([p[0], p[1]]);
    }
    latLngs.push([end.lat, end.lon]);
    return latLngs;
  }
}
