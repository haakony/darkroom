import type { Crop } from "./doc";

/** Aspect presets of the crop tool; `ratio` is width / height in pixels, null when free. */
export const ASPECTS = [
  { key: "original", label: "Original" },
  { key: "free", label: "Free" },
  { key: "1:1", label: "1:1", ratio: 1 },
  { key: "3:2", label: "3:2", ratio: 3 / 2 },
  { key: "4:5", label: "4:5", ratio: 4 / 5 },
  { key: "16:9", label: "16:9", ratio: 16 / 9 },
] as const;
export type AspectKey = (typeof ASPECTS)[number]["key"];
export type Handle = "n" | "s" | "e" | "w" | "ne" | "nw" | "se" | "sw" | "move";

export const MAX_ANGLE = 45;
const MIN = 0.03;
const EPS = 1e-6;
export const FULL: Crop = { x: 0, y: 0, w: 1, h: 1, angle: 0 };

/** The crop in image pixels with the image height as 1 (so the width is `a`, its aspect). */
interface Box {
  cx: number;
  cy: number;
  hw: number;
  hh: number;
  angle: number;
}
const toBox = (c: Crop, a: number): Box => ({ cx: (c.x + c.w / 2) * a, cy: c.y + c.h / 2, hw: (c.w * a) / 2, hh: c.h / 2, angle: c.angle });
const fromBox = (b: Box, a: number): Crop => ({ x: (b.cx - b.hw) / a, y: b.cy - b.hh, w: (2 * b.hw) / a, h: 2 * b.hh, angle: b.angle });

/** Corners of the area the core samples: the box turned by -angle about its centre (y down). */
export function quad(c: Crop, a: number): [number, number][] {
  const b = toBox(c, a);
  const r = (b.angle * Math.PI) / 180;
  const [sin, cos] = [Math.sin(r), Math.cos(r)];
  return [
    [-1, -1],
    [1, -1],
    [1, 1],
    [-1, 1],
  ].map(([u, v]) => {
    const du = u * b.hw;
    const dv = v * b.hh;
    return [b.cx + cos * du + sin * dv, b.cy - sin * du + cos * dv];
  });
}

/** True when the sampled area stays inside the image, so no edge pixels get repeated. */
export const fits = (c: Crop, a: number) => quad(c, a).every(([x, y]) => x >= -EPS && x <= a + EPS && y >= -EPS && y <= 1 + EPS);

/** Shrinks the crop about its centre (moved inside the image first) until it fits. */
export function fitToImage(c: Crop, a: number): Crop {
  const b = toBox(c, a);
  b.cx = Math.min(a, Math.max(0, b.cx));
  b.cy = Math.min(1, Math.max(0, b.cy));
  let s = 1;
  for (const [x, y] of quad(fromBox(b, a), a)) {
    const ox = x - b.cx;
    const oy = y - b.cy;
    if (ox > EPS) s = Math.min(s, (a - b.cx) / ox);
    if (ox < -EPS) s = Math.min(s, b.cx / -ox);
    if (oy > EPS) s = Math.min(s, (1 - b.cy) / oy);
    if (oy < -EPS) s = Math.min(s, b.cy / -oy);
  }
  return fromBox({ ...b, hw: b.hw * s, hh: b.hh * s }, a);
}

/** The pixel ratio a preset asks for, turned to match the crop's current orientation. */
export function aspectRatio(key: AspectKey, a: number, c: Crop): number | null {
  const p = ASPECTS.find((x) => x.key === key)!;
  const r = key === "original" ? a : "ratio" in p ? p.ratio : null;
  if (r === null) return null;
  const landscape = c.w * a >= c.h;
  return landscape ? Math.max(r, 1 / r) : Math.min(r, 1 / r);
}

/** The largest crop of `ratio` inside the current one, same centre and angle, kept in the image. */
export function setAspect(c: Crop, ratio: number | null, a: number): Crop {
  if (ratio === null) return c;
  const b = toBox(c, a);
  const hw = Math.min(b.hw, b.hh * ratio);
  return fitToImage(fromBox({ ...b, hw, hh: hw / ratio }, a), a);
}

/** A new straighten angle; the crop shrinks from `base` (the crop when the drag began) to fit. */
export const setAngle = (base: Crop, angle: number, a: number): Crop =>
  fitToImage({ ...base, angle: Math.max(-MAX_ANGLE, Math.min(MAX_ANGLE, angle)) }, a);

function moved(b: Box, h: Handle, dx: number, dy: number, ratio: number | null, a: number): Box {
  if (h === "move") return { ...b, cx: b.cx + dx, cy: b.cy + dy };
  const r = (b.angle * Math.PI) / 180;
  // pointer delta in the crop's own axes (u along its width, v along its height)
  const du = dx * Math.cos(r) - dy * Math.sin(r);
  const dv = dx * Math.sin(r) + dy * Math.cos(r);
  const su = h.includes("e") ? 1 : h.includes("w") ? -1 : 0;
  const sv = h.includes("s") ? 1 : h.includes("n") ? -1 : 0;
  let w = Math.max(MIN, 2 * b.hw + su * du);
  let hh2 = Math.max(MIN, 2 * b.hh + sv * dv);
  if (ratio !== null) {
    if (su && sv) w = Math.max(w, hh2 * ratio);
    else if (sv) w = hh2 * ratio;
    hh2 = w / ratio;
  }
  // the opposite edge (or the centre line, for an unmoved axis) stays where it was
  const ou = su * (w / 2 - b.hw);
  const ov = sv * (hh2 / 2 - b.hh);
  const [sin, cos] = [Math.sin(r), Math.cos(r)];
  return { ...b, hw: w / 2, hh: hh2 / 2, cx: b.cx + cos * ou + sin * ov, cy: b.cy - sin * ou + cos * ov };
}

/** Crop after dragging a handle by (dx, dy) image pixels (height = 1), stopped at the image edge. */
export function dragHandle(start: Crop, h: Handle, dx: number, dy: number, ratio: number | null, a: number): Crop {
  const b = toBox(start, a);
  const at = (tx: number, ty: number) => fromBox(moved(b, h, dx * tx, dy * ty, ratio, a), a);
  const full = at(1, 1);
  if (fits(full, a)) return full;
  // bisect the furthest fitting fraction, axis by axis unless the aspect is locked
  const best = (f: (t: number) => Crop) => {
    let lo = 0;
    let hi = 1;
    for (let k = 0; k < 24; k++) {
      const m = (lo + hi) / 2;
      if (fits(f(m), a)) lo = m;
      else hi = m;
    }
    return lo;
  };
  if (!fits(start, a)) return fitToImage(full, a);
  if (ratio !== null && h !== "move") {
    const t = best((t) => at(t, t));
    return at(t, t);
  }
  const tx = best((t) => at(t, 0));
  return at(tx, best((t) => at(tx, t)));
}

/** Screen pixel delta to image units, for a displayed image `dispH` pixels tall. */
export const toImage = (dx: number, dy: number, dispH: number) => [dx / dispH, dy / dispH] as const;
