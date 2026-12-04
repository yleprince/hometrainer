// Elevation profile drawn on a canvas, coloured by grade. Used on the journey page
// (hover to find a point on the map) and on the ride screen (the stretch around the
// rider, with their position).
//
// Points are the route API's compact arrays: [lat, lon, ele_m, cum_m, grade_percent].

const GRADE_COLORS = [
  [2, "#86efac"],   // flat
  [4, "#fde047"],
  [6, "#fdba74"],
  [9, "#f87171"],
  [Infinity, "#b91c1c"],
];

function gradeColor(grade) {
  return GRADE_COLORS.find(([max]) => grade < max)[1];
}

export class ElevationProfile {
  /**
   * @param {HTMLCanvasElement} canvas sized by CSS; redrawn when it resizes
   * @param {Array<number[]>} points
   * @param {{onHover?: (distM: number|null) => void, labels?: boolean}} options
   */
  constructor(canvas, points, { onHover, labels = true } = {}) {
    this.canvas = canvas;
    this.points = points;
    this.labels = labels;
    this.totalM = points[points.length - 1][3];
    this.viewFrom = 0;
    this.viewTo = this.totalM;
    this.position = null;
    this.hover = null;

    if (onHover) {
      const distanceAt = (event) => {
        const rect = canvas.getBoundingClientRect();
        const x = Math.min(Math.max(event.clientX - rect.left, 0), rect.width);
        return this.viewFrom + (x / rect.width) * (this.viewTo - this.viewFrom);
      };
      canvas.addEventListener("pointermove", (event) => {
        this.hover = distanceAt(event);
        this.draw();
        onHover(this.hover);
      });
      canvas.addEventListener("pointerleave", () => {
        this.hover = null;
        this.draw();
        onHover(null);
      });
    }
    new ResizeObserver(() => this.draw()).observe(canvas);
  }

  /** Marks the rider's position (metres from the start), or clears it with null. */
  setPosition(distM) {
    this.position = distM;
    this.draw();
  }

  /** Shows only `fromM`..`toM` of the route (clamped); the whole route by default. */
  setView(fromM, toM) {
    this.viewFrom = Math.max(0, fromM);
    this.viewTo = Math.min(this.totalM, Math.max(toM, this.viewFrom + 1));
  }

  /** Elevation range of the points in view, at least 50 m so flat roads look flat. */
  elevationRange() {
    let min = Infinity;
    let max = -Infinity;
    for (const p of this.points) {
      if (p[3] < this.viewFrom - 10 || p[3] > this.viewTo + 10) continue;
      min = Math.min(min, p[2]);
      max = Math.max(max, p[2]);
    }
    const pad = Math.max(0, 50 - (max - min)) / 2;
    return [min - pad, max + pad];
  }

  draw() {
    const { canvas, points } = this;
    const width = canvas.clientWidth;
    const height = canvas.clientHeight;
    if (width === 0 || height === 0) return;
    const dpr = window.devicePixelRatio || 1;
    canvas.width = Math.round(width * dpr);
    canvas.height = Math.round(height * dpr);
    const ctx = canvas.getContext("2d");
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    ctx.clearRect(0, 0, width, height);

    const top = this.labels ? 14 : 2;
    const bottom = height - (this.labels ? 14 : 0);
    const [minEle, maxEle] = this.elevationRange();
    const y = (ele) => bottom - ((ele - minEle) / (maxEle - minEle)) * (bottom - top);
    const span = this.viewTo - this.viewFrom;
    const xOf = (distM) => ((distM - this.viewFrom) / span) * width;

    // One column per CSS pixel, coloured by the grade at that distance.
    let i = 0;
    while (i + 1 < points.length && points[i + 1][3] <= this.viewFrom) i++;
    const outline = [];
    for (let x = 0; x <= width; x++) {
      const d = this.viewFrom + (x / width) * span;
      while (i + 1 < points.length && points[i + 1][3] <= d) i++;
      const p = points[i];
      const next = points[Math.min(i + 1, points.length - 1)];
      const segment = next[3] - p[3];
      const t = segment > 0 ? (d - p[3]) / segment : 0;
      const ele = p[2] + (next[2] - p[2]) * t;
      const yy = y(ele);
      outline.push([x, yy]);
      ctx.fillStyle = gradeColor(p[4]);
      ctx.fillRect(x, yy, 1, bottom - yy);
    }
    ctx.beginPath();
    outline.forEach(([x, yy], k) => (k === 0 ? ctx.moveTo(x, yy) : ctx.lineTo(x, yy)));
    ctx.strokeStyle = "rgba(0,0,0,0.45)";
    ctx.lineWidth = 1;
    ctx.stroke();

    if (this.labels) {
      ctx.fillStyle = getComputedStyle(canvas).color;
      ctx.font = "11px system-ui, sans-serif";
      ctx.textBaseline = "top";
      ctx.fillText(Math.round(maxEle) + " m", 2, 0);
      ctx.textBaseline = "bottom";
      ctx.fillText(Math.round(minEle) + " m", 2, height);
      ctx.textAlign = "right";
      ctx.fillText((this.viewTo / 1000).toFixed(1) + " km", width - 2, height);
      ctx.textAlign = "left";
    }

    const marker = (distM, color) => {
      const x = xOf(distM);
      ctx.beginPath();
      ctx.moveTo(x, top);
      ctx.lineTo(x, bottom);
      ctx.strokeStyle = color;
      ctx.lineWidth = 2;
      ctx.stroke();
    };
    if (this.position !== null) marker(this.position, "#f97316");
    if (this.hover !== null) marker(this.hover, "#1e293b");
  }
}
