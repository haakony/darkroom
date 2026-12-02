import type { Section } from "../api/client";
import type { Item } from "./layout";

/** Justified rows: photos keep their shape, each row is scaled to fill the width exactly. */
export interface Justified {
  kind: "justified";
  header: number;
  pad: number;
  width: number;
  target: number;
  sections: Section[];
  /** Top of each section (its header, when labelled). */
  tops: Float64Array;
  total: number;
  rows: number;
  /** First view index of each row; rows run in view order across sections. */
  rowStart: Uint32Array;
  rowTop: Float64Array;
  /** Box height of each row, padding included. */
  rowH: Float32Array;
  /** First row of each section. */
  secRow: Uint32Array;
  aspect: Uint32Array | undefined;
}

const MIN_ASPECT = 0.33;
const MAX_ASPECT = 4;

/** Width / height of photo `i`; 3:2 when unknown, clamped so one panorama cannot flatten a row. */
export function aspectAt(aspect: Uint32Array | undefined, i: number): number {
  const a = aspect ? aspect[i] / 1000 : 0;
  return a > 0 ? Math.min(MAX_ASPECT, Math.max(MIN_ASPECT, a)) : 1.5;
}

function grow<T extends Uint32Array | Float64Array | Float32Array>(a: T, n: number): T {
  if (n < a.length) return a;
  const b = new (a.constructor as { new (n: number): T })(a.length * 2);
  b.set(a);
  return b;
}

/** One pass over the photos; rows whose fitted height is nearest the target win. */
export function computeJustified(
  sections: Section[],
  aspect: Uint32Array | undefined,
  width: number,
  target: number,
  header = 36,
  pad = 4,
): Justified {
  const count = sections.length ? sections[sections.length - 1].start + sections[sections.length - 1].count : 0;
  const cap = Math.max(16, (count >> 2) + sections.length);
  let rowStart = new Uint32Array(cap);
  let rowTop = new Float64Array(cap);
  let rowH = new Float32Array(cap);
  const tops = new Float64Array(sections.length);
  const secRow = new Uint32Array(sections.length);
  const fit = (sumA: number, k: number) => (width - 2 * pad * k) / sumA + 2 * pad;
  let rows = 0;
  let y = 0;
  for (let s = 0; s < sections.length; s++) {
    const sec = sections[s];
    tops[s] = y;
    if (sec.label) y += header;
    secRow[s] = rows;
    const end = sec.start + sec.count;
    let i = sec.start;
    while (i < end) {
      let sumA = 0;
      let j = i;
      let h = target;
      let prev = Infinity;
      for (;;) {
        sumA += aspectAt(aspect, j);
        j++;
        h = fit(sumA, j - i);
        if (h <= target) {
          if (j - i > 1 && prev - target < target - h) {
            j--;
            h = prev;
          }
          break;
        }
        if (j >= end) {
          h = target;
          break;
        }
        prev = h;
      }
      rowStart = grow(rowStart, rows);
      rowTop = grow(rowTop, rows);
      rowH = grow(rowH, rows);
      rowStart[rows] = i;
      rowTop[rows] = y;
      rowH[rows] = h;
      rows++;
      y += h;
      i = j;
    }
  }
  return { kind: "justified", header, pad, width, target, sections, tops, total: y, rows, rowStart, rowTop, rowH, secRow, aspect };
}

const rowEnd = (l: Justified, r: number) =>
  r + 1 < l.rows ? l.rowStart[r + 1] : l.sections.length ? l.sections[l.sections.length - 1].start + l.sections[l.sections.length - 1].count : 0;

/** Row holding view index `index` (binary search on row starts). */
export function rowOfIndex(l: Justified, index: number): number {
  let lo = 0;
  let hi = l.rows - 1;
  while (lo < hi) {
    const mid = (lo + hi + 1) >> 1;
    if (l.rowStart[mid] <= index) lo = mid;
    else hi = mid - 1;
  }
  return lo;
}

/** First row whose bottom is below `y` (binary search on row tops). */
export function rowAt(l: Justified, y: number): number {
  let lo = 0;
  let hi = l.rows - 1;
  while (lo < hi) {
    const mid = (lo + hi) >> 1;
    if (l.rowTop[mid] + l.rowH[mid] <= y) lo = mid + 1;
    else hi = mid;
  }
  return lo;
}

const boxW = (l: Justified, i: number, h: number) => aspectAt(l.aspect, i) * (h - 2 * l.pad) + 2 * l.pad;

function rowCells(l: Justified, r: number, out: Item[]) {
  const h = l.rowH[r];
  let x = 0;
  for (let i = l.rowStart[r], end = rowEnd(l, r); i < end; i++) {
    const w = boxW(l, i, h);
    out.push({ kind: "cell", index: i, top: l.rowTop[r], left: x, width: w, height: h });
    x += w;
  }
}

function sectionAt(l: Justified, y: number): number {
  let lo = 0;
  let hi = l.tops.length - 1;
  while (lo < hi) {
    const mid = (lo + hi + 1) >> 1;
    if (l.tops[mid] <= y) lo = mid;
    else hi = mid - 1;
  }
  return lo;
}

export function visibleJustified(l: Justified, offset: number, height: number, overscan = 0): Item[] {
  const out: Item[] = [];
  if (!l.rows) return out;
  const y0 = offset - overscan;
  const y1 = offset + height + overscan;
  for (let s = sectionAt(l, Math.max(0, y0)); s < l.sections.length && l.tops[s] < y1; s++) {
    if (l.sections[s].label && l.tops[s] + l.header > y0) out.push({ kind: "header", section: s, top: l.tops[s] });
  }
  for (let r = rowAt(l, Math.max(0, y0)); r < l.rows && l.rowTop[r] < y1; r++) rowCells(l, r, out);
  return out;
}

/** Box of one photo; O(log rows + photos in its row). */
export function justifiedBox(l: Justified, index: number) {
  const r = rowOfIndex(l, index);
  const h = l.rowH[r];
  let left = 0;
  for (let i = l.rowStart[r]; i < index; i++) left += boxW(l, i, h);
  return { row: r, top: l.rowTop[r], height: h, left, width: boxW(l, index, h) };
}

export function isFirstRow(l: Justified, index: number): boolean {
  const r = rowOfIndex(l, index);
  return l.secRow[sectionAt(l, l.rowTop[r])] === r;
}

/** Arrow keys: left and right by one, up and down to the photo nearest in x in the next row. */
export function stepJustified(l: Justified, count: number, index: number, key: string): number {
  if (key === "ArrowLeft") return Math.max(0, index - 1);
  if (key === "ArrowRight") return Math.min(count - 1, index + 1);
  if (key !== "ArrowUp" && key !== "ArrowDown") return index;
  const b = justifiedBox(l, index);
  const r = b.row + (key === "ArrowDown" ? 1 : -1);
  if (r < 0 || r >= l.rows) return index;
  const cx = b.left + b.width / 2;
  const cells: Item[] = [];
  rowCells(l, r, cells);
  let best = index;
  let dist = Infinity;
  for (const c of cells) {
    if (c.kind !== "cell") continue;
    const d = Math.abs(c.left + c.width / 2 - cx);
    if (d < dist) [best, dist] = [c.index, d];
  }
  return best;
}
