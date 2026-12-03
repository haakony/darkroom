import type { PassState, Person, PeopleList } from "./api";

/** Named people by name, then unnamed groups largest first; dismissed suggestions removed. */
export function splitPeople(people: Person[], query = "", dismissed: ReadonlySet<string> = new Set()) {
  const q = query.trim().toLowerCase();
  const hit = (n: string | null | undefined) => !q || !!n?.toLowerCase().includes(q);
  const named = people.filter((p) => p.name !== null && hit(p.name));
  named.sort((a, b) => byName(a.name!, b.name!) || a.id - b.id);
  const unnamed = people
    .filter((p) => p.name === null)
    .map((p) => (p.suggest && dismissed.has(suggestKey(p)) ? { ...p, suggest: null } : p))
    .filter((p) => !q || hit(p.suggest?.name))
    .sort((a, b) => b.count - a.count || a.id - b.id);
  return { named, unnamed };
}

/** Identifies a "not this person" answer to a suggestion: the group and whom it suggested. */
export const suggestKey = (p: Person) => `${p.id}:${p.suggest?.id ?? ""}`;

/** Names in use, for the name field's completions. */
export const namesOf = (people: Person[]) =>
  people.flatMap((p) => (p.name === null ? [] : [p.name])).sort(byName);

/** Names in reading order: case-blind, numbers by value ("Person 2" before "Person 10"). */
const byName = (a: string, b: string) => a.localeCompare(b, undefined, { sensitivity: "base", numeric: true });

export const personLabel = (p: Pick<Person, "name"> | undefined) => p?.name ?? "Unnamed group";

export interface Selection {
  ids: Set<number>;
  /** The face a shift-click extends from. */
  anchor: number | null;
}
export const NO_SELECTION: Selection = { ids: new Set(), anchor: null };

/** A click on face `id` of `order`: plain picks it alone, toggle adds or drops it, shift adds the
 * range from the anchor (keeping what toggle had picked). */
export function clickSelect(sel: Selection, order: number[], id: number, mods: { shift?: boolean; toggle?: boolean }): Selection {
  if (mods.shift && sel.anchor !== null) {
    const a = order.indexOf(sel.anchor);
    const b = order.indexOf(id);
    if (a >= 0 && b >= 0) {
      const ids = new Set(mods.toggle ? sel.ids : []);
      for (let i = Math.min(a, b); i <= Math.max(a, b); i++) ids.add(order[i]);
      return { ids, anchor: sel.anchor };
    }
  }
  if (mods.toggle) {
    const ids = new Set(sel.ids);
    if (ids.has(id)) ids.delete(id);
    else ids.add(id);
    return { ids, anchor: id };
  }
  return { ids: new Set([id]), anchor: id };
}

/** Selected faces still shown, in display order. */
export const selectedInOrder = (sel: Selection, order: number[]) => order.filter((id) => sel.ids.has(id));

/** Faces a drag from face `id` carries: the selection when it holds `id`, else just `id`. */
export const dragFaces = (sel: Selection, order: number[], id: number) => (sel.ids.has(id) ? selectedInOrder(sel, order) : [id]);

export const FACES_MIME = "application/x-nr-faces";
export const PERSON_MIME = "application/x-nr-person";

/** What is being dragged in the People view: faces out of a person, or a whole person. */
export type Drag = { faces: number[]; from: number } | { person: number };

export type DropAction = { kind: "move"; faces: number[]; person: number } | { kind: "merge"; id: number; into: number };

/** The request a drop onto person `target` makes; null when it would change nothing. */
export function dropAction(drag: Drag | null, target: number): DropAction | null {
  if (!drag) return null;
  if ("person" in drag) return drag.person === target ? null : { kind: "merge", id: drag.person, into: target };
  if (drag.from === target || !drag.faces.length) return null;
  return { kind: "move", faces: drag.faces, person: target };
}

/** Rows of `cols` cells of `cell` px to render for a scroll position, with overscan rows. */
export function gridWindow(scrollTop: number, viewH: number, cell: number, cols: number, count: number, overscan = 2) {
  const rows = cols > 0 ? Math.ceil(count / cols) : 0;
  if (!rows || cell <= 0) return { first: 0, last: 0, rows };
  const r0 = Math.max(0, Math.floor(scrollTop / cell) - overscan);
  const r1 = Math.min(rows, Math.ceil((scrollTop + viewH) / cell) + overscan);
  return { first: r0 * cols, last: Math.min(count, r1 * cols), rows };
}

export type Tone = "info" | "busy" | "warn" | "error";

/** The pass line at the top of the People view; live job progress wins over the listed state. */
export function passStatus(list: Pick<PeopleList, "models" | "fetch" | "pass" | "scanned" | "faces">, job?: { done: number; total: number }): { tone: Tone; text: string } | null {
  if (!list.models)
    return {
      tone: "warn",
      text: `Face recognition is not available in this build: its models are missing. Run ${list.fetch ?? "tools/fetch-models.sh"} before building or packaging Negative Room.`,
    };
  const p: PassState = list.pass;
  if (p.state === "error") return { tone: "error", text: `Finding faces stopped: ${p.error ?? "unknown error"}` };
  const n = (d: number, t: number) => `${d.toLocaleString("en")} of ${t.toLocaleString("en")} photos`;
  if (job && job.total && job.done < job.total) return { tone: "busy", text: `Finding faces: ${n(job.done, job.total)}` };
  if (p.state === "running") return { tone: "busy", text: p.total ? `Finding faces: ${n(p.done, p.total)}` : "Finding faces…" };
  if (p.state === "waiting") return { tone: "busy", text: "Finding faces after indexing finishes…" };
  if (p.state === "off") return { tone: "info", text: "Face finding has not started yet." };
  return null;
}
