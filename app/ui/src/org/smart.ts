import type { Filter, Flag } from "../api/client";

/** One smart-album rule; each maps to fields of the core's `Filter`. With "match all" each kind
 * appears at most once (the filter ANDs its fields); "match any" ORs one sub-filter per rule. */
export type Rule =
  | { kind: "rating"; op: "atLeast" | "atMost" | "exactly" | "between"; value: number; max?: number }
  | { kind: "flag"; values: Flag[] }
  | { kind: "label"; values: number[] }
  | { kind: "keyword"; ids: number[]; mode: "any" | "all" }
  | { kind: "keywordNot"; ids: number[] }
  | { kind: "date"; from: string; to: string }
  | { kind: "camera"; value: string }
  | { kind: "folder"; id: number; recursive: boolean }
  | { kind: "album"; id: number }
  | { kind: "text"; value: string }
  | { kind: "location"; value: boolean }
  | { kind: "area"; bbox: [number, number, number, number] }
  | { kind: "person"; id: number }
  | { kind: "missing"; value: boolean };

export type RuleKind = Rule["kind"];
export type Match = "all" | "any";

export const RULE_NAMES: Record<RuleKind, string> = {
  rating: "Rating",
  flag: "Flag",
  label: "Colour label",
  keyword: "Keyword",
  keywordNot: "Keyword is not",
  date: "Capture date",
  camera: "Camera",
  folder: "Folder",
  album: "Album",
  text: "Text",
  location: "Location",
  area: "Map area",
  person: "Person",
  missing: "File",
};

/** Kinds the "Add rule" menu offers; a map area comes from the map view only. */
export const ADDABLE: RuleKind[] = (Object.keys(RULE_NAMES) as RuleKind[]).filter((k) => k !== "area");

export function newRule(kind: RuleKind, firstFolder = 0, firstAlbum = 0, firstPerson = 0): Rule {
  switch (kind) {
    case "rating":
      return { kind, op: "atLeast", value: 3 };
    case "flag":
      return { kind, values: ["pick"] };
    case "label":
      return { kind, values: [1] };
    case "keyword":
      return { kind, ids: [], mode: "any" };
    case "keywordNot":
      return { kind, ids: [] };
    case "date":
      return { kind, from: "", to: "" };
    case "camera":
    case "text":
      return { kind, value: "" };
    case "folder":
      return { kind, id: firstFolder, recursive: true };
    case "album":
      return { kind, id: firstAlbum };
    case "location":
      return { kind, value: true };
    case "area":
      return { kind, bbox: [-180, -90, 180, 90] };
    case "person":
      return { kind, id: firstPerson };
    case "missing":
      return { kind, value: true };
  }
}

/** Capture times are camera-local wall-clock seconds stored as if UTC, so a day is UTC midnight. */
const DAY = /^(\d{4})-(\d{2})-(\d{2})$/;
export function dayToSeconds(day: string): number | undefined {
  const m = DAY.exec(day);
  return m ? Date.UTC(+m[1], +m[2] - 1, +m[3]) / 1000 : undefined;
}
export const secondsToDay = (t: number) => new Date(Math.floor(t / 86_400) * 86_400_000).toISOString().slice(0, 10);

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
      case "keywordNot":
        if (r.ids.length) f.keywords_not = [...r.ids];
        break;
      case "date": {
        const lo = dayToSeconds(r.from);
        const hi = dayToSeconds(r.to);
        if (lo !== undefined) f.time_min = lo;
        if (hi !== undefined) f.time_max = hi + 86_399;
        break;
      }
      case "camera":
        if (r.value.trim()) f.camera = r.value.trim();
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
      case "location":
        f.has_gps = r.value;
        break;
      case "area":
        f.bbox = [...r.bbox];
        break;
      case "person":
        if (r.id) f.person = r.id;
        break;
      case "missing":
        f.missing = r.value;
        break;
    }
  }
  return f;
}

/** Rules for a flat filter (a saved spec or the filter bar); view-only fields (`collapse_stacks`,
 * `stack`) are dropped and `any` is left to `filterToSmart`. */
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
  if (f.keywords_not?.length) out.push({ kind: "keywordNot", ids: [...f.keywords_not] });
  if (f.time_min !== undefined || f.time_max !== undefined)
    out.push({ kind: "date", from: f.time_min !== undefined ? secondsToDay(f.time_min) : "", to: f.time_max !== undefined ? secondsToDay(f.time_max) : "" });
  if (f.camera?.trim()) out.push({ kind: "camera", value: f.camera.trim() });
  if (f.folder) out.push({ kind: "folder", id: f.folder, recursive: f.recursive ?? true });
  if (f.album) out.push({ kind: "album", id: f.album });
  if (f.text?.trim()) out.push({ kind: "text", value: f.text.trim() });
  if (f.has_gps !== undefined) out.push({ kind: "location", value: f.has_gps });
  if (f.bbox) out.push({ kind: "area", bbox: [...f.bbox] });
  if (f.person) out.push({ kind: "person", id: f.person });
  if (f.missing !== undefined) out.push({ kind: "missing", value: f.missing });
  return out;
}

const isEmpty = (f: Filter) => Object.keys(f).length === 0;

/** The filter for rules matched all together or any one of them; `kept` holds conditions the
 * editor could not show, saved back unchanged (ANDed with the rules). */
export function smartToFilter(match: Match, rules: Rule[], kept: Filter = {}): Filter {
  if (match === "all") return { ...rulesToFilter(rules), ...kept };
  const subs = rules.map((r) => rulesToFilter([r])).filter((f) => !isEmpty(f));
  return subs.length ? { ...kept, any: subs } : { ...kept };
}

/** The editor's view of a filter: "any" when it is just an OR of one-rule sub-filters. */
export function filterToSmart(f: Filter): { match: Match; rules: Rule[]; kept: Filter } {
  const { any, collapse_stacks: _c, stack: _s, ...flat } = f;
  if (!any) return { match: "all", rules: filterToRules(flat), kept: {} };
  const parts = any.map(filterToRules);
  const simple = parts.every((p, i) => p.length === 1 && !("any" in any[i] || "stack" in any[i] || "collapse_stacks" in any[i]));
  if (simple && filterToRules(flat).length === 0 && any.length > 0) return { match: "any", rules: parts.flat(), kept: {} };
  return { match: "all", rules: filterToRules(flat), kept: { any } };
}
