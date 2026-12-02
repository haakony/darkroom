/** Fields the M1 core adds to PhotoInfo; optional until client.ts gains them. */
export type Exif = Partial<Record<"iso" | "aperture" | "shutter" | "focal", number | null>>;

export const SURVEY_MAX = 48;

/** Survey: the selection (at most max, the run around focus), else focus and its neighbours. */
export function surveyIndices(sorted: number[], focus: number, count: number, max = SURVEY_MAX, neighbours = 6): number[] {
  if (sorted.length) {
    if (sorted.length <= max) return sorted;
    let at = sorted.findIndex((i) => i >= focus);
    if (at < 0) at = sorted.length - 1;
    const start = Math.max(0, Math.min(at - Math.floor(max / 2), sorted.length - max));
    return sorted.slice(start, start + max);
  }
  const n = Math.min(neighbours, count);
  const start = Math.max(0, Math.min(focus - Math.floor((n - 1) / 2), count - n));
  return Array.from({ length: n }, (_, k) => start + k);
}

/** Compare candidate after cand in direction dir: next selected index, or next view index, never focus. */
export function compareStep(sorted: number[], focus: number, cand: number, count: number, dir: 1 | -1): number {
  const pool = sorted.filter((i) => i !== focus);
  if (pool.length) {
    let at = pool.findIndex((i) => (dir > 0 ? i > cand : i >= cand));
    if (dir > 0) return pool[at < 0 ? 0 : at];
    at = (at < 0 ? pool.length : at) - 1;
    return pool[at < 0 ? pool.length - 1 : at];
  }
  if (count < 2) return focus;
  let next = cand;
  do next = (next + dir + count) % count;
  while (next === focus);
  return next;
}

/** First candidate when compare opens: next in selection after focus, else the next photo. */
export const firstCandidate = (sorted: number[], focus: number, count: number) =>
  compareStep(sorted, focus, focus, count, 1);

export function shutterText(s: number): string {
  if (s >= 1) return `${Number(s.toFixed(1))} s`;
  return `1/${Math.round(1 / s)} s`;
}

/** "ISO 400 · f/2.8 · 1/250 s · 50 mm", skipping what the photo lacks. */
export function exposureText(p: Exif): string {
  const parts: string[] = [];
  if (p.iso) parts.push(`ISO ${p.iso}`);
  if (p.aperture) parts.push(`f/${Number(p.aperture.toFixed(1))}`);
  if (p.shutter) parts.push(shutterText(p.shutter));
  if (p.focal) parts.push(`${Math.round(p.focal)} mm`);
  return parts.join(" · ");
}

/** Capture times are camera-local wall clock stored as UTC, so format them in UTC. */
export function dateText(t: number | null): string {
  if (t === null) return "—";
  return new Date(t * 1000).toISOString().replace("T", " ").slice(0, 19);
}

export type InfoMode = 0 | 1 | 2;
export const nextInfoMode = (m: InfoMode): InfoMode => ((m + 1) % 3) as InfoMode;

/** Keys a viewer must leave to App: modes, panels, and anything with Ctrl, Cmd or Alt. */
export function isAppKey(e: { key: string; ctrlKey?: boolean; metaKey?: boolean; altKey?: boolean }): boolean {
  if (e.ctrlKey || e.metaKey || e.altKey) return true;
  return e.key === "Tab" || ["g", "e", "c", "n", "b"].includes(e.key.toLowerCase());
}
