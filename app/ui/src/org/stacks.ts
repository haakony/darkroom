import type { ViewData } from "../api/client";
import { indexOfId } from "../library/lookup";

/** An unfolded stack: its top's photo id and the other members with their view data. */
export interface Unfolded {
  top: number;
  ids: number[];
  info: number[];
  aspect: number[];
}

/** View indices [start, end) of one unfolded stack, top first. */
export interface Band {
  start: number;
  end: number;
}

/** Inserts each unfolded stack's members right after its top; the base view is left alone.
 * Sections grow where members land and every later index shifts, burst starts included. */
export function unfold(base: ViewData, groups: Unfolded[]): { view: ViewData; bands: Band[] } {
  const placed = groups
    .map((g) => ({ g, at: indexOfId(base, g.top) }))
    .filter((p) => p.at >= 0 && p.g.ids.length > 0)
    .sort((a, b) => a.at - b.at);
  if (!placed.length) return { view: base, bands: [] };
  const extra = placed.reduce((a, p) => a + p.g.ids.length, 0);
  const n = base.count + extra;
  const ids = new Uint32Array(n);
  const info = new Uint32Array(n);
  const aspect = base.aspect ? new Uint32Array(n) : undefined;
  const stack = base.stack ? new Uint32Array(n) : undefined;
  const burst = base.burst ? new Uint32Array(n) : undefined;
  // Where old index i lands: i plus the members inserted after tops before it.
  const shiftAt = (i: number) => {
    let s = 0;
    for (const p of placed) {
      if (p.at < i) s += p.g.ids.length;
      else break;
    }
    return s;
  };
  const bands: Band[] = [];
  let from = 0;
  let to = 0;
  const copy = (end: number) => {
    const len = end - from;
    ids.set(base.ids.subarray(from, end), to);
    info.set(base.info.subarray(from, end), to);
    aspect?.set(base.aspect!.subarray(from, end), to);
    stack?.set(base.stack!.subarray(from, end), to);
    if (burst) for (let i = from; i < end; i++) burst[to + i - from] = base.burst![i] + shiftAt(base.burst![i]);
    to += len;
    from = end;
  };
  for (const { g, at } of placed) {
    copy(at + 1);
    const top = to - 1;
    const k = g.ids.length;
    for (let j = 0; j < k; j++) {
      ids[to + j] = g.ids[j];
      info[to + j] = g.info[j] >>> 0;
      if (aspect) aspect[to + j] = g.aspect[j] ?? 1500;
      if (stack) stack[to + j] = stack[top];
      if (burst) burst[to + j] = to + j;
    }
    bands.push({ start: top, end: to + k });
    to += k;
  }
  copy(base.count);
  const sections = base.sections.map((s) => {
    const start = s.start + shiftAt(s.start);
    const end = s.start + s.count;
    return { ...s, start, count: end + shiftAt(end) - start };
  });
  return { view: { count: n, sections, ids, info, aspect, burst, stack }, bands };
}

export type BandPart = "start" | "mid" | "end" | "only" | null;

/** Which part of a band view index i is, for the frame drawn around unfolded stacks. */
export function bandPart(bands: Band[], i: number): BandPart {
  let lo = 0;
  let hi = bands.length - 1;
  while (lo <= hi) {
    const mid = (lo + hi) >> 1;
    const b = bands[mid];
    if (i < b.start) hi = mid - 1;
    else if (i >= b.end) lo = mid + 1;
    else return b.end - b.start === 1 ? "only" : i === b.start ? "start" : i === b.end - 1 ? "end" : "mid";
  }
  return null;
}

/** The band holding i, if any. */
export const bandOf = (bands: Band[], i: number): Band | undefined => bands.find((b) => i >= b.start && i < b.end);

/** Candidate members of a stack of `count` around its top in an uncollapsed, time-sorted view:
 * neighbours with the same stack size, nearest first, within `window` places on either side. */
export function memberCandidates(full: ViewData, topId: number, count: number, window = 64): number[] {
  const at = indexOfId(full, topId);
  if (at < 0 || !full.stack) return [];
  const out: number[] = [];
  for (let d = 1; d <= window; d++) {
    for (const i of [at - d, at + d]) if (i >= 0 && i < full.count && full.stack[i] === count) out.push(i);
  }
  return out;
}
