import type { Filter, Flag } from "../api/client";

/** One smart-album rule. Only what the core's `Filter` can express is offered, and every rule
 * must hold (the core's filter is an AND of its fields), so each kind appears at most once. */
export type Rule =
  | { kind: "rating"; op: "atLeast" | "atMost" | "exactly" | "between"; value: number; max?: number }
  | { kind: "flag"; values: Flag[] }
  | { kind: "label"; values: number[] }
  | { kind: "keyword"; ids: number[]; mode: "any" | "all" }
  | { kind: "folder"; id: number; recursive: boolean }
  | { kind: "album"; id: number }
  | { kind: "text"; value: string }
  | { kind: "missing"; value: boolean };

export type RuleKind = Rule["kind"];

export const RULE_NAMES: Record<RuleKind, string> = {
  rating: "Rating",
  flag: "Flag",
  label: "Colour label",
  keyword: "Keyword",
  folder: "Folder",
  album: "Album",
  text: "Text",
  missing: "File",
};

export function newRule(kind: RuleKind, firstFolder = 0, firstAlbum = 0): Rule {
  switch (kind) {
    case "rating":
      return { kind, op: "atLeast", value: 3 };
    case "flag":
      return { kind, values: ["pick"] };
    case "label":
      return { kind, values: [1] };
    case "keyword":
      return { kind, ids: [], mode: "any" };
    case "folder":
      return { kind, id: firstFolder, recursive: true };
    case "album":
      return { kind, id: firstAlbum };
    case "text":
      return { kind, value: "" };
    case "missing":
      return { kind, value: true };
  }
}

/** The filter the rules describe; rules left empty (no keywords, blank text) add nothing. */
export function rulesToFilter(rules: Rule[]): Filter {
  const f: Filter = {};
  for (const r of rules) {
    switch (r.kind) {
      case "rating":
        if (r.op === "between") {
          f.rating_min = Math.min(r.value, r.max ?? 5);
          f.rating_max = Math.max(r.value, r.max ?? 5);
          break;
        }
        if (r.op !== "atMost") f.rating_min = r.value;
        if (r.op !== "atLeast") f.rating_max = r.value;
        break;
      case "flag":
        if (r.values.length) f.flags = [...r.values];
        break;
      case "label":
        if (r.values.length) f.labels = [...r.values];
        break;
      case "keyword":
        if (r.ids.length) {
          f.keywords = [...r.ids];
          if (r.mode === "all") f.keywords_mode = "all";
        }
        break;
      case "folder":
        if (r.id) {
          f.folder = r.id;
          if (!r.recursive) f.recursive = false;
        }
        break;
      case "album":
        if (r.id) f.album = r.id;
        break;
      case "text":
        if (r.value.trim()) f.text = r.value.trim();
        break;
      case "missing":
        f.missing = r.value;
        break;
    }
  }
  return f;
}

/** Rules for a filter (a saved spec or the filter bar); view-only fields such as
 * `collapse_stacks` are not rules and are dropped. */
export function filterToRules(f: Filter): Rule[] {
  const out: Rule[] = [];
  const lo = f.rating_min ?? 0;
  const hi = f.rating_max ?? 5;
  if (lo > 0 && hi < 5) out.push(lo === hi ? { kind: "rating", op: "exactly", value: lo } : { kind: "rating", op: "between", value: lo, max: hi });
  else if (lo > 0) out.push({ kind: "rating", op: "atLeast", value: lo });
  else if (hi < 5) out.push({ kind: "rating", op: "atMost", value: hi });
  if (f.flags?.length) out.push({ kind: "flag", values: [...f.flags] });
  if (f.labels?.length) out.push({ kind: "label", values: [...f.labels] });
  if (f.keywords?.length) out.push({ kind: "keyword", ids: [...f.keywords], mode: f.keywords_mode ?? "any" });
  if (f.folder) out.push({ kind: "folder", id: f.folder, recursive: f.recursive ?? true });
  if (f.album) out.push({ kind: "album", id: f.album });
  if (f.text?.trim()) out.push({ kind: "text", value: f.text.trim() });
  if (f.missing !== undefined) out.push({ kind: "missing", value: f.missing });
  return out;
}
