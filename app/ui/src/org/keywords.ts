import type { Keyword } from "../api/org";

/** `places/Norway/Lofoten` for every keyword id. */
export function keywordPaths(list: Keyword[]): Map<number, string> {
  const byId = new Map(list.map((k) => [k.id, k]));
  const out = new Map<number, string>();
  const path = (k: Keyword, depth = 0): string => {
    const known = out.get(k.id);
    if (known !== undefined) return known;
    const p = k.parent != null ? byId.get(k.parent) : undefined;
    const s = p && depth < 64 ? `${path(p, depth + 1)}/${k.name}` : k.name;
    out.set(k.id, s);
    return s;
  };
  list.forEach((k) => path(k));
  return out;
}

export interface Suggestion {
  id: number;
  path: string;
}

/** Normalises a typed path: trims each level, drops empty ones, `a / b` -> `a/b`. */
export const cleanPath = (q: string) =>
  q
    .split("/")
    .map((s) => s.trim())
    .filter(Boolean)
    .join("/");

/** How well `w` sits inside level `lv`: a whole trailing word (2), a word start (3), anywhere (4). */
function inWord(lv: string, w: string): number {
  let best = 4;
  for (let i = lv.indexOf(w); i > 0; i = lv.indexOf(w, i + 1)) {
    if (!/[\s\-_.,]/.test(lv[i - 1])) continue;
    best = Math.min(best, i + w.length === lv.length ? 2 : 3);
  }
  return best;
}

/** Keywords for a typed query, best first: a level starting with the query beats a substring,
 * and a typed path (`places/nor`) must match level by level from some level down. */
export function suggest(query: string, paths: Map<number, string>, limit = 8): Suggestion[] {
  const q = cleanPath(query).toLowerCase();
  if (!q) return [];
  const want = q.split("/");
  const scored: [number, number, string][] = [];
  for (const [id, path] of paths) {
    const levels = path.toLowerCase().split("/");
    let best = Infinity;
    for (let s = 0; s + want.length <= levels.length; s++) {
      let score = 0;
      for (let j = 0; j < want.length && score < Infinity; j++) {
        const lv = levels[s + j];
        const w = want[j];
        const last = j === want.length - 1;
        if (lv === w) continue;
        if (last && lv.startsWith(w)) score += 1;
        else if (last && lv.includes(w)) score += inWord(lv, w);
        else score = Infinity;
      }
      // Prefer the match on the keyword itself (its last level) over a parent's.
      if (score < Infinity) best = Math.min(best, score + (s + want.length === levels.length ? 0 : 5));
    }
    if (best < Infinity) scored.push([best, id, path]);
  }
  scored.sort((a, b) => a[0] - b[0] || a[2].length - b[2].length || a[2].localeCompare(b[2]));
  return scored.slice(0, limit).map(([, id, path]) => ({ id, path }));
}

/** The keyword whose path is exactly `query` (case-insensitive), if any. */
export function exactMatch(query: string, paths: Map<number, string>): number | undefined {
  const q = cleanPath(query).toLowerCase();
  for (const [id, p] of paths) if (p.toLowerCase() === q) return id;
  return undefined;
}

export interface Chip {
  id: number;
  /** Photos of the selection that carry the keyword. */
  n: number;
  /** Photos looked at. */
  m: number;
}

/** One chip per keyword across the photos' keyword lists; partial when n < m. */
export function chipCounts(perPhoto: number[][], paths?: Map<number, string>): Chip[] {
  const m = perPhoto.length;
  const counts = new Map<number, number>();
  for (const kws of perPhoto) for (const id of new Set(kws)) counts.set(id, (counts.get(id) ?? 0) + 1);
  const out = [...counts].map(([id, n]) => ({ id, n, m }));
  const name = (id: number) => paths?.get(id) ?? String(id);
  out.sort((a, b) => b.n - a.n || name(a.id).localeCompare(name(b.id)));
  return out;
}

/** Alt+n and palette toggles: remove when every target has it, else add to the rest. */
export const toggleAdds = (chips: Chip[], id: number, targets: number) => (chips.find((c) => c.id === id)?.n ?? 0) < targets;

export interface KwNode {
  k: Keyword;
  kids: KwNode[];
  /** Direct count plus every descendant's: an upper bound, since a photo can carry several. */
  sum: number;
}

export function keywordTree(list: Keyword[]): KwNode[] {
  const nodes = new Map(list.map((k) => [k.id, { k, kids: [] as KwNode[], sum: k.count }]));
  const top: KwNode[] = [];
  for (const n of nodes.values()) (n.k.parent != null && nodes.get(n.k.parent)?.kids ? nodes.get(n.k.parent)!.kids : top).push(n);
  const sum = (n: KwNode): number => (n.sum = n.k.count + n.kids.reduce((a, c) => a + sum(c), 0));
  top.forEach(sum);
  return top;
}
