import type { MarkChange } from "../api/client";

/** One burst: view indices [start, end), its 0-based ordinal k among n bursts. */
export interface BurstRange {
  k: number;
  n: number;
  start: number;
  end: number;
}

/** Sorted view indices where a burst begins; without burst data every photo is its own burst. */
export function burstStarts(burst: ArrayLike<number> | undefined, count: number): Uint32Array {
  if (!burst) return Uint32Array.from({ length: count }, (_, i) => i);
  let n = 0;
  for (let i = 0; i < count; i++) if (i === 0 || burst[i] !== burst[i - 1]) n++;
  const out = new Uint32Array(n);
  for (let i = 0, j = 0; i < count; i++) if (i === 0 || burst[i] !== burst[i - 1]) out[j++] = i;
  return out;
}

/** The burst holding view index i (binary search over the starts). */
export function burstAt(starts: Uint32Array, count: number, i: number): BurstRange {
  let lo = 0;
  let hi = starts.length - 1;
  while (lo < hi) {
    const mid = (lo + hi + 1) >> 1;
    if (starts[mid] <= i) lo = mid;
    else hi = mid - 1;
  }
  const end = lo + 1 < starts.length ? starts[lo + 1] : count;
  return { k: lo, n: starts.length, start: starts[lo] ?? 0, end };
}

/** "Burst 3 of 41 · 7 frames in 12 s"; seconds is null until capture times are known. */
export function burstHeader(r: BurstRange, seconds: number | null): string {
  const frames = r.end - r.start;
  const head = `Burst ${(r.k + 1).toLocaleString("en")} of ${r.n.toLocaleString("en")}`;
  if (frames === 1) return `${head} · single photo`;
  const span = seconds === null ? "" : ` in ${Math.round(seconds)} s`;
  return `${head} · ${frames} frames${span}`;
}

/** The burst's reference frame: its first picked frame, else its first frame. */
export function referenceFrame(r: BurstRange, isPick: (i: number) => boolean): number {
  for (let i = r.start; i < r.end; i++) if (isPick(i)) return i;
  return r.start;
}

/** The two cull panes: reference beside the current frame, or current beside the next frame. */
export function cullPair(r: BurstRange, focus: number, reference: number) {
  if (focus !== reference) return { left: reference, right: focus as number | null, current: "right" as const };
  const next = focus + 1 < r.end ? focus + 1 : null;
  return { left: focus, right: next, current: "left" as const };
}

/** Where focus goes after a mark in cull mode: next frame, which is the next burst after the last. */
export const nextAfterMark = (focus: number, count: number) => Math.min(focus + 1, Math.max(0, count - 1));

/** First frame of the next (dir 1) or previous (dir -1) burst. */
export function burstStep(starts: Uint32Array, count: number, focus: number, dir: 1 | -1): number {
  const r = burstAt(starts, count, focus);
  if (dir > 0) return r.end < count ? r.end : r.start;
  if (focus !== r.start) return r.start;
  return r.k > 0 ? starts[r.k - 1] : r.start;
}

/** Bursts of two or more frames only: cull mode skips single photos. */
export interface RealBursts {
  starts: Uint32Array;
  ends: Uint32Array;
}

export function realBursts(starts: Uint32Array, count: number): RealBursts {
  const s: number[] = [];
  const e: number[] = [];
  for (let k = 0; k < starts.length; k++) {
    const end = k + 1 < starts.length ? starts[k + 1] : count;
    if (end - starts[k] >= 2) s.push(starts[k]), e.push(end);
  }
  return { starts: Uint32Array.from(s), ends: Uint32Array.from(e) };
}

/** Ordinal of the real burst holding i, else of the first one after i (n when none). */
function realIndex(rb: RealBursts, i: number): number {
  let lo = 0;
  let hi = rb.starts.length;
  while (lo < hi) {
    const mid = (lo + hi) >> 1;
    if (rb.ends[mid] <= i) lo = mid + 1;
    else hi = mid;
  }
  return lo;
}

/** The real burst holding i, or null when i is a single photo. */
export function realBurstAt(rb: RealBursts, i: number): BurstRange | null {
  const k = realIndex(rb, i);
  if (k >= rb.starts.length || rb.starts[k] > i) return null;
  return { k, n: rb.starts.length, start: rb.starts[k], end: rb.ends[k] };
}

/** Where cull mode lands from i: i itself inside a burst, else the next burst, else the last. */
export function snapToBurst(rb: RealBursts, i: number): number {
  const n = rb.starts.length;
  if (!n) return i;
  const k = realIndex(rb, i);
  if (k >= n) return rb.starts[n - 1];
  return rb.starts[k] <= i ? i : rb.starts[k];
}

/** First frame of the next (1) or previous (-1) real burst; from inside a burst, -1 first goes to
 * its own first frame. Stays put at either end. */
export function realStep(rb: RealBursts, focus: number, dir: 1 | -1): number {
  const n = rb.starts.length;
  if (!n) return focus;
  const k = realIndex(rb, focus);
  const inside = k < n && rb.starts[k] <= focus;
  if (dir > 0) {
    const next = inside ? k + 1 : k;
    return next < n ? rb.starts[next] : focus;
  }
  if (inside && focus !== rb.starts[k]) return rb.starts[k];
  return k > 0 ? rb.starts[k - 1] : focus;
}

/** Next frame after a mark or →: the next frame of the burst, after its last the next burst. */
export function realNext(rb: RealBursts, focus: number): number {
  const r = realBurstAt(rb, focus);
  if (r && focus + 1 < r.end) return focus + 1;
  return realStep(rb, focus, 1);
}

/** ←: the previous frame, before the first the last frame of the previous burst. */
export function realPrev(rb: RealBursts, focus: number): number {
  const r = realBurstAt(rb, focus);
  if (r && focus > r.start) return focus - 1;
  const k = r ? r.k : realIndex(rb, focus);
  return k > 0 ? rb.ends[k - 1] - 1 : focus;
}

export interface MarkCall {
  indices: number[];
  change: MarkChange;
}

/** Shift+Enter: keep the current frame as pick and reject the rest of its burst. */
export function keepPickRejectRest(r: BurstRange, current: number): MarkCall[] {
  const rest: number[] = [];
  for (let i = r.start; i < r.end; i++) if (i !== current) rest.push(i);
  const calls: MarkCall[] = [{ indices: [current], change: { flag: "pick" } }];
  if (rest.length) calls.push({ indices: rest, change: { flag: "reject" } });
  return calls;
}
