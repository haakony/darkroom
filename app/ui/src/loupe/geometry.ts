export interface Rect {
  x: number;
  y: number;
  w: number;
  h: number;
}

/** Normalised image point at the viewport centre while zoomed; shared between linked panes. */
export interface Zoom {
  on: boolean;
  cx: number;
  cy: number;
}
export const NO_ZOOM: Zoom = { on: false, cx: 0.5, cy: 0.5 };

const clamp = (v: number, lo: number, hi: number) => Math.min(hi, Math.max(lo, v));

/** Image of aspect (w / h) fitted and centred in a W x H box. */
export function fitRect(W: number, H: number, aspect: number): Rect {
  const a = aspect > 0 ? aspect : 1.5;
  const w = Math.min(W, H * a);
  const h = w / a;
  return { x: (W - w) / 2, y: (H - h) / 2, w, h };
}

/** Pixel size whose long edge is edge, as the core's tiers are cut. */
export function tierSize(aspect: number, edge: number): { w: number; h: number } {
  const a = clamp(aspect > 0 ? aspect : 1.5, 0.1, 10);
  return a >= 1 ? { w: edge, h: Math.max(1, Math.round(edge / a)) } : { w: Math.max(1, Math.round(edge * a)), h: edge };
}

/** Keep the view inside the image along one axis; an image smaller than the view stays centred. */
export function clampCenter(c: number, view: number, size: number): number {
  if (size <= view) return 0.5;
  const half = view / 2 / size;
  return clamp(c, half, 1 - half);
}

/** Centre that keeps the image point under the pointer in place when zooming from fit to size. */
export function zoomAt(px: number, py: number, W: number, H: number, fit: Rect, zw: number, zh: number): Zoom {
  const u = clamp((px - fit.x) / fit.w, 0, 1);
  const v = clamp((py - fit.y) / fit.h, 0, 1);
  return { on: true, cx: clampCenter(u + (W / 2 - px) / zw, W, zw), cy: clampCenter(v + (H / 2 - py) / zh, H, zh) };
}

/** Top-left of the zoomed image in the viewport. */
export function zoomOrigin(z: Zoom, W: number, H: number, zw: number, zh: number) {
  return { x: W / 2 - clampCenter(z.cx, W, zw) * zw, y: H / 2 - clampCenter(z.cy, H, zh) * zh };
}

/** Drag by (dx, dy) screen pixels. */
export function pan(z: Zoom, dx: number, dy: number, W: number, H: number, zw: number, zh: number): Zoom {
  return { on: true, cx: clampCenter(z.cx - dx / zw, W, zw), cy: clampCenter(z.cy - dy / zh, H, zh) };
}

/** Visible slice [first, last) of a strip of equal cells, with overscan cells either side. */
export function stripWindow(offset: number, viewport: number, cell: number, count: number, overscan = 2) {
  if (cell <= 0 || count <= 0) return { first: 0, last: 0 };
  const first = clamp(Math.floor(offset / cell) - overscan, 0, count);
  const last = clamp(Math.ceil((offset + viewport) / cell) + overscan, 0, count);
  return { first, last };
}

/** Strip offset that centres cell i, clamped to the strip's ends. */
export function centerOffset(i: number, cell: number, viewport: number, count: number): number {
  const max = Math.max(0, count * cell - viewport);
  return clamp(i * cell + cell / 2 - viewport / 2, 0, max);
}

export interface SurveyGrid {
  cols: number;
  rows: number;
  cellW: number;
  cellH: number;
}

/** Columns that give the photos the most total screen area in a W x H box. */
export function surveyGrid(aspects: number[], W: number, H: number, gap = 8): SurveyGrid {
  const n = Math.max(1, aspects.length);
  let best: SurveyGrid = { cols: 1, rows: n, cellW: W, cellH: H / n };
  let bestArea = -1;
  for (let cols = 1; cols <= n; cols++) {
    const rows = Math.ceil(n / cols);
    const cellW = (W - gap * (cols + 1)) / cols;
    const cellH = (H - gap * (rows + 1)) / rows;
    if (cellW <= 0 || cellH <= 0) continue;
    let area = 0;
    for (const a of aspects) {
      const r = fitRect(cellW, cellH, a);
      area += r.w * r.h;
    }
    if (area > bestArea + 1e-6) {
      bestArea = area;
      best = { cols, rows, cellW, cellH };
    }
  }
  return best;
}
