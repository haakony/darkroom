import type { Section } from "../api/client";

export interface Layout {
  cols: number;
  cell: number;
  header: number;
  sections: Section[];
  tops: Float64Array;
  total: number;
}

export type Item =
  | { kind: "header"; section: number; top: number }
  | { kind: "cell"; index: number; top: number; left: number };

const headerOf = (l: Layout, s: Section) => (s.label ? l.header : 0);

/** Uniform grid with a header row per section; pure arithmetic, so any offset is O(log sections). */
export function computeLayout(sections: Section[], width: number, target: number, header = 36): Layout {
  const cols = Math.max(1, Math.floor(width / target));
  const cell = width / cols;
  const tops = new Float64Array(sections.length);
  const l: Layout = { cols, cell, header, sections, tops, total: 0 };
  let y = 0;
  sections.forEach((s, i) => {
    tops[i] = y;
    y += headerOf(l, s) + Math.ceil(s.count / cols) * cell;
  });
  l.total = y;
  return l;
}

function sectionAt(l: Layout, y: number): number {
  let lo = 0;
  let hi = l.tops.length - 1;
  while (lo < hi) {
    const mid = (lo + hi + 1) >> 1;
    if (l.tops[mid] <= y) lo = mid;
    else hi = mid - 1;
  }
  return lo;
}

export function visibleItems(l: Layout, offset: number, height: number, overscan = 0): Item[] {
  const out: Item[] = [];
  if (!l.sections.length) return out;
  const y0 = offset - overscan;
  const y1 = offset + height + overscan;
  for (let s = sectionAt(l, Math.max(0, y0)); s < l.sections.length && l.tops[s] < y1; s++) {
    const sec = l.sections[s];
    const h = headerOf(l, sec);
    if (h && l.tops[s] + h > y0) out.push({ kind: "header", section: s, top: l.tops[s] });
    const body = l.tops[s] + h;
    const rows = Math.ceil(sec.count / l.cols);
    const r0 = Math.max(0, Math.floor((y0 - body) / l.cell));
    const r1 = Math.min(rows - 1, Math.floor((y1 - body) / l.cell));
    for (let r = r0; r <= r1; r++) {
      for (let c = 0; c < l.cols; c++) {
        const i = r * l.cols + c;
        if (i >= sec.count) break;
        out.push({ kind: "cell", index: sec.start + i, top: body + r * l.cell, left: c * l.cell });
      }
    }
  }
  return out;
}

/** Section holding view position `index`. */
export function sectionOfIndex(l: Layout, index: number): number {
  let lo = 0;
  let hi = l.sections.length - 1;
  while (lo < hi) {
    const mid = (lo + hi + 1) >> 1;
    if (l.sections[mid].start <= index) lo = mid;
    else hi = mid - 1;
  }
  return lo;
}

export function cellTop(l: Layout, index: number): number {
  const s = sectionOfIndex(l, index);
  const sec = l.sections[s];
  return l.tops[s] + headerOf(l, sec) + Math.floor((index - sec.start) / l.cols) * l.cell;
}

/** View index one step from `index` in a direction, staying in the same column across sections. */
export function step(l: Layout, count: number, index: number, key: string): number {
  if (key === "ArrowLeft") return Math.max(0, index - 1);
  if (key === "ArrowRight") return Math.min(count - 1, index + 1);
  const s = sectionOfIndex(l, index);
  const sec = l.sections[s];
  const col = (index - sec.start) % l.cols;
  if (key === "ArrowDown") {
    const next = index + l.cols;
    if (next < sec.start + sec.count) return next;
    const lastRowStart = sec.start + Math.floor((sec.count - 1) / l.cols) * l.cols;
    if (index < lastRowStart) return sec.start + sec.count - 1;
    if (s + 1 >= l.sections.length) return index;
    const ns = l.sections[s + 1];
    return ns.start + Math.min(col, ns.count - 1);
  }
  if (key === "ArrowUp") {
    if (index - l.cols >= sec.start) return index - l.cols;
    if (s === 0) return index;
    const ps = l.sections[s - 1];
    const lastRow = Math.floor((ps.count - 1) / l.cols) * l.cols;
    return ps.start + Math.min(lastRow + col, ps.count - 1);
  }
  return index;
}
