export const BINS = 64;
export const MAX_COUNT = 65535;

/** The `x-nr-histogram` header: 3 x 64 u16 LE (R, G, B), base64. Null when malformed. */
export function decodeHistogram(b64: string | null): [number[], number[], number[]] | null {
  if (!b64) return null;
  let bin: string;
  try {
    bin = atob(b64);
  } catch {
    return null;
  }
  if (bin.length !== 3 * BINS * 2) return null;
  const ch = (c: number) => Array.from({ length: BINS }, (_, i) => bin.charCodeAt((c * BINS + i) * 2) | (bin.charCodeAt((c * BINS + i) * 2 + 1) << 8));
  return [ch(0), ch(1), ch(2)];
}

/** Closed SVG area path of one channel in a w x h box, scaled to the tallest bin of all three. */
export function histogramPath(bins: number[], max: number, w: number, h: number): string {
  const m = Math.max(1, max);
  const step = w / (bins.length - 1);
  let d = `M0,${h}`;
  bins.forEach((v, i) => (d += `L${(i * step).toFixed(1)},${(h - (Math.sqrt(v / m) * h)).toFixed(1)}`));
  return d + `L${w},${h}Z`;
}

/** Shared scale for the three channels; the end bins (clipped pixels) do not set it. */
export const histogramMax = (chs: number[][]) => Math.max(1, ...chs.flatMap((c) => c.slice(1, -1)));

/** Clipping warnings: share of the tallest bin sitting in the darkest and brightest bins. */
export function clipping(chs: number[][], max: number): { shadows: boolean; highlights: boolean } {
  const at = (i: number) => Math.max(...chs.map((c) => c[i]));
  return { shadows: at(0) > max * 0.25, highlights: at(BINS - 1) > max * 0.25 };
}
