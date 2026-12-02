import type { Changed, ViewData } from "../api/client";

const cache = new WeakMap<ViewData, (id: number) => number>();

function build(view: ViewData): (id: number) => number {
  const ids = view.ids;
  let max = 0;
  for (let i = 0; i < ids.length; i++) if (ids[i] > max) max = ids[i];
  if (max <= ids.length * 4 + 1024) {
    const t = new Int32Array(max + 1).fill(-1);
    for (let i = 0; i < ids.length; i++) t[ids[i]] = i;
    return (id) => (id < t.length ? t[id] : -1);
  }
  const m = new Map<number, number>();
  for (let i = 0; i < ids.length; i++) m.set(ids[i], i);
  return (id) => m.get(id) ?? -1;
}

/** View index of a photo id, or -1; the table is built on first use and kept per view. */
export function indexOfId(view: ViewData, id: number): number {
  let f = cache.get(view);
  if (!f) cache.set(view, (f = build(view)));
  return f(id);
}

/** Writes the core's [id, marks] pairs into `view.info`, keeping each photo's colour bits. */
export function patchMarks(view: ViewData, changed: Changed | null): number {
  let n = 0;
  for (const [id, marks] of changed ?? []) {
    const i = indexOfId(view, id);
    if (i < 0) continue;
    view.info[i] = ((view.info[i] & 0xffffff) | ((marks & 0xff) << 24)) >>> 0;
    n++;
  }
  return n;
}
