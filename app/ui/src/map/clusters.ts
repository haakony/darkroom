import type { Cluster } from "../api/client";

export type Box = [number, number, number, number];

/** MapLibre zooms count 512 px tiles and the core's clusters 256 px ones, so the core's
 * 64 px cells stay 64 screen pixels wide at core zoom = map zoom + 1. */
export const coreZoom = (mapZoom: number) => Math.max(0, mapZoom + 1);

/** Map bounds for the core; a view half the world wide or more goes as every longitude,
 * since the core's clusters panic on a nearly world-wide box that crosses 180°. */
export function boundsBox(west: number, south: number, east: number, north: number): Box {
  const lat = (v: number) => Math.max(-90, Math.min(90, v));
  if (east - west >= WIDE_LON) return [-180, lat(south), 180, lat(north)];
  return [west, lat(south), east, lat(north)];
}
const WIDE_LON = 180;

/** A cluster's extent as a library filter box, widened a little so a single point
 * (or photos at one spot) still matches after float rounding. */
export function filterBox(b: Box, pad = 1e-4): Box {
  return [b[0] - pad, Math.max(-90, b[1] - pad), b[2] + pad, Math.min(90, b[3] + pad)];
}

/** Union of cluster extents, for fitting the map to the photos; null when there are none. */
export function extent(cs: Cluster[]): Box | null {
  if (!cs.length) return null;
  return cs.reduce<Box>((a, c) => [Math.min(a[0], c.bbox[0]), Math.min(a[1], c.bbox[1]), Math.max(a[2], c.bbox[2]), Math.max(a[3], c.bbox[3])], [...cs[0].bbox]);
}

/** Marker diameter in pixels: a photo is a 40 px thumbnail, bigger clusters grow with log(count). */
export function markerSize(count: number): number {
  if (count <= 1) return 40;
  return Math.round(Math.min(56, 42 + 3 * Math.log10(count)));
}

export const countLabel = (n: number) => (n < 1000 ? String(n) : n < 100_000 ? `${(n / 1000).toFixed(n < 10_000 ? 1 : 0)}k` : `${Math.round(n / 1000)}k`);

/** Stable key for a marker: same place, count and sample means the same element. */
export const clusterKey = (c: Cluster) => `${c.lat.toFixed(5)},${c.lon.toFixed(5)},${c.count},${c.sample}`;

/** Which markers to add and which keys to drop, keeping the ones still shown. */
export function diffMarkers(old: Iterable<string>, next: Cluster[]): { add: Cluster[]; remove: string[] } {
  const want = new Map(next.map((c) => [clusterKey(c), c]));
  const have = new Set(old);
  return {
    add: [...want].filter(([k]) => !have.has(k)).map(([, c]) => c),
    remove: [...have].filter((k) => !want.has(k)),
  };
}

/** Runs `fn` `ms` after the last call; `flush` runs a pending call now, `cancel` drops it. */
export function debounce<A extends unknown[]>(fn: (...a: A) => void, ms: number) {
  let t: ReturnType<typeof setTimeout> | undefined;
  let last: A | null = null;
  const run = () => {
    t = undefined;
    const a = last;
    last = null;
    if (a) fn(...a);
  };
  const call = (...a: A) => {
    last = a;
    if (t !== undefined) clearTimeout(t);
    t = setTimeout(run, ms);
  };
  call.flush = () => {
    if (t !== undefined) clearTimeout(t);
    run();
  };
  call.cancel = () => {
    if (t !== undefined) clearTimeout(t);
    t = undefined;
    last = null;
  };
  return call;
}

/** Keeps only the newest request: starting one aborts the one before, and a stale
 * answer resolves to undefined instead of overwriting a newer one. */
export class Latest {
  private ctl: AbortController | null = null;
  private seq = 0;
  async run<T>(fn: (signal: AbortSignal) => Promise<T>): Promise<T | undefined> {
    this.ctl?.abort();
    const ctl = (this.ctl = new AbortController());
    const n = ++this.seq;
    try {
      const v = await fn(ctl.signal);
      return n === this.seq ? v : undefined;
    } catch (e) {
      if (ctl.signal.aborted || n !== this.seq) return undefined;
      throw e;
    }
  }
  cancel() {
    this.ctl?.abort();
    this.seq++;
  }
}
