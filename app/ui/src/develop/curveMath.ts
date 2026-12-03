import type { Point } from "./doc";

/** Smallest x gap between neighbouring points (the core dedups closer ones). */
export const GAP = 0.01;
export const MAX_POINTS = 32;
const clamp = (v: number, lo: number, hi: number) => Math.min(hi, Math.max(lo, v));

/** Monotone cubic (Fritsch-Carlson) through sorted points, as the core evaluates it. */
export function spline(points: Point[]): (x: number) => number {
  const xs = points.map((p) => p[0]);
  const ys = points.map((p) => p[1]);
  const n = xs.length;
  const d = xs.slice(0, -1).map((x, i) => (ys[i + 1] - ys[i]) / Math.max(1e-6, xs[i + 1] - x));
  const ms = xs.map((_, i) => (i === 0 ? d[0] : i === n - 1 ? d[n - 2] : d[i - 1] * d[i] <= 0 ? 0 : (d[i - 1] + d[i]) / 2));
  for (let i = 0; i < n - 1; i++) {
    if (d[i] === 0) {
      ms[i] = ms[i + 1] = 0;
      continue;
    }
    const a = ms[i] / d[i];
    const b = ms[i + 1] / d[i];
    const s = a * a + b * b;
    if (s > 9) {
      const t = 3 / Math.sqrt(s);
      ms[i] = t * a * d[i];
      ms[i + 1] = t * b * d[i];
    }
  }
  return (x) => {
    if (x <= xs[0]) return ys[0];
    if (x >= xs[n - 1]) return ys[n - 1];
    let i = 0;
    while (i < n - 2 && xs[i + 1] <= x) i++;
    const h = Math.max(1e-6, xs[i + 1] - xs[i]);
    const t = (x - xs[i]) / h;
    const t2 = t * t;
    const t3 = t2 * t;
    return clamp((2 * t3 - 3 * t2 + 1) * ys[i] + (t3 - 2 * t2 + t) * h * ms[i] + (-2 * t3 + 3 * t2) * ys[i + 1] + (t3 - t2) * h * ms[i + 1], 0, 1);
  };
}

/** Index of the point within `r` (in curve units) of (x, y), nearest first; -1 when none. */
export function hitPoint(points: Point[], x: number, y: number, r: number): number {
  let best = -1;
  let bestD = r;
  points.forEach(([px, py], i) => {
    const dd = Math.hypot(px - x, py - y);
    if (dd <= bestD) (best = i), (bestD = dd);
  });
  return best;
}

/** Adds a point at x on the current curve (or at y when given); returns the points and its index. */
export function addPoint(points: Point[], x: number, y?: number): { points: Point[]; index: number } {
  if (points.length >= MAX_POINTS) return { points, index: -1 };
  x = clamp(x, 0, 1);
  const at = points.findIndex((p) => p[0] > x);
  if (at <= 0) return { points, index: -1 };
  if (x - points[at - 1][0] < GAP || points[at][0] - x < GAP) return { points, index: -1 };
  const p: Point = [x, clamp(y ?? spline(points)(x), 0, 1)];
  return { points: [...points.slice(0, at), p, ...points.slice(at)], index: at };
}

/** Moves point i, kept between its neighbours so the order never changes. */
export function movePoint(points: Point[], i: number, x: number, y: number): Point[] {
  const lo = i === 0 ? 0 : points[i - 1][0] + GAP;
  const hi = i === points.length - 1 ? 1 : points[i + 1][0] - GAP;
  const out = points.slice();
  out[i] = [clamp(x, lo, Math.max(lo, hi)), clamp(y, 0, 1)];
  return out;
}

/** Removes an inner point; the two end points stay. */
export function removePoint(points: Point[], i: number): Point[] {
  if (i <= 0 || i >= points.length - 1) return points;
  return points.filter((_, k) => k !== i);
}

export const isLinear = (points: Point[]) => points.every(([x, y]) => Math.abs(x - y) < 1e-4) && points.length === 2;

/** SVG path of the curve in a size x size box, y up. */
export function curvePath(points: Point[], size: number, steps = 64): string {
  const f = spline(points);
  let d = "";
  for (let k = 0; k <= steps; k++) {
    const x = k / steps;
    d += `${k ? "L" : "M"}${(x * size).toFixed(1)},${((1 - f(x)) * size).toFixed(1)}`;
  }
  return d;
}
