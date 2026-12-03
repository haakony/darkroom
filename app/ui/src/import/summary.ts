import type { FolderChoices, ImportFolder, ImportJob, ImportSummary, SavedCatalog } from "../api/client";

/** Longest lists the core keeps in a summary (`LIST_CAP` in nr-lrcat); counts stay exact. */
export const LIST_CAP = 500;

export interface Row {
  label: string;
  value: string;
  /** Worth a second look (missing files, things left out). */
  warn?: boolean;
  /** The whole text when `label` is shortened. */
  full?: string;
}

export interface Section {
  title: string;
  rows: Row[];
  /** Named items under the section, such as skipped smart collections with their reasons. */
  items?: string[];
  /** Items the core did not list (its lists stop at LIST_CAP). */
  more?: number;
}

const n = (v: number) => v.toLocaleString();
const plural = (v: number, one: string, many = `${one}s`) => `${n(v)} ${v === 1 ? one : many}`;

/** A long path cut to its last folders, which tell more than the start. */
export function shortPath(p: string, max = 46): string {
  if (p.length <= max) return p;
  const parts = p.split(/(?<=[\\/])/);
  let out = "";
  for (let i = parts.length - 1; i >= 0 && out.length + parts[i].length <= max - 2; i--) out = parts[i] + out;
  const sep = p.includes("/") ? "/" : "\\";
  return `…${out ? sep + out : p.slice(-(max - 1))}`;
}

const STEPS = ["matching files", "folders", "marks", "keywords", "albums", "stacks", "finishing"];

/** One line of progress for a running job. */
export function phaseText(j: Pick<ImportJob, "phase" | "done" | "total" | "dry_run">): string {
  switch (j.phase) {
    case "read":
      return "Reading the Lightroom catalog…";
    case "roots":
      return j.dry_run ? "Checking folders…" : "Adding folders…";
    case "index":
      return `Indexing folders: ${n(j.done)} of ${n(j.total)} done`;
    case "apply":
      return `${j.dry_run ? "Checking" : "Applying"} ${STEPS[Math.min(j.done, STEPS.length - 1)]} (${n(j.done + 1)} of ${n(j.total)})`;
    case "done":
      return "Done";
  }
}

/** Progress from 0 to 1 over the whole job, for a bar. */
export function progress(j: Pick<ImportJob, "phase" | "done" | "total">): number {
  const frac = j.total ? Math.min(1, j.done / j.total) : 0;
  const span: Record<ImportJob["phase"], [number, number]> = { read: [0, 0.1], roots: [0.1, 0.2], index: [0.2, 0.7], apply: [0.7, 1], done: [1, 1] };
  const [a, b] = span[j.phase];
  return a + (b - a) * frac;
}

/** The summary as titled sections of label/value rows, worded for a preview or a result. */
export function summarySections(s: ImportSummary): Section[] {
  const dry = s.dry_run;
  const will = (now: string, then: string) => (dry ? now : then);
  const f = s.files;
  const out: Section[] = [];
  out.push({
    title: "Folders",
    rows: s.roots.map((r) => ({
      label: shortPath(r.path || r.lr_path),
      full: r.path || r.lr_path,
      value:
        r.status === "unused"
          ? "not found on this computer (not needed)"
          : !r.on_disk
            ? "not found on this computer"
            : r.status === "reused"
              ? "already in the library"
              : will("will be added", "added"),
      warn: !r.on_disk && r.status !== "unused",
    })),
  });
  out.push({
    title: "Photos",
    rows: [
      { label: "In the catalog", value: `${n(f.images)} (${n(f.masters)} files)` },
      { label: "Matched to library photos", value: n(f.matched) },
      ...(f.elsewhere ? [{ label: "Of these, found elsewhere by file name and capture time", value: n(f.elsewhere) }] : []),
      ...(f.copies ? [{ label: "Extra copies of those photos (get the same marks)", value: n(f.copies) }] : []),
      ...(dry && f.to_index ? [{ label: "To index first", value: n(f.to_index) }] : []),
      ...(f.missing ? [{ label: "Missing on disk (kept as missing photos)", value: n(f.missing), warn: true }] : []),
      ...(f.left_out ? [{ label: "Not found anywhere (left out)", value: n(f.left_out), warn: true }] : []),
      ...(f.skipped ? [{ label: "In folders you skipped", value: n(f.skipped) }] : []),
      ...(f.unsupported ? [{ label: "Formats we can't show (left out)", value: n(f.unsupported), warn: true }] : []),
      ...(f.not_indexed ? [{ label: "On disk but not indexed", value: n(f.not_indexed), warn: true }] : []),
    ],
  });
  const m = s.marks;
  out.push({
    title: "Ratings, flags and labels",
    rows: [
      { label: "Rated", value: n(m.rated) },
      { label: "Picked / rejected", value: `${n(m.picked)} / ${n(m.rejected)}` },
      { label: "Colour labels", value: n(m.labelled) },
      ...(dry ? [] : [{ label: "Photos whose marks changed", value: n(m.changed) }]),
    ],
  });
  if (s.unknown_labels.length) {
    out.push({
      title: "Label names with no colour (imported without a label)",
      rows: [],
      items: s.unknown_labels.map((l) => `“${l.text}” · ${plural(l.count, "photo")}`),
    });
  }
  const k = s.keywords;
  out.push({
    title: "Keywords",
    rows: [
      { label: "In the catalog", value: n(k.lr) },
      { label: will("New", "Created"), value: n(k.created) },
      { label: "Already in the library", value: n(k.existing) },
      { label: will("Photos to tag", "Photos tagged"), value: n(k.photos) },
    ],
  });
  const a = s.albums;
  out.push({
    title: "Collections",
    rows: [
      { label: "Sets / collections / smart", value: `${n(a.sets)} / ${n(a.manual)} / ${n(a.smart)}` },
      { label: will("New albums", "Albums created"), value: n(a.created) },
      ...(a.reused ? [{ label: "From an earlier import (reused)", value: n(a.reused) }] : []),
      { label: will("Photos to add to albums", "Photos added to albums"), value: n(a.photos_added) },
    ],
  });
  if (s.smart_skipped.length) {
    out.push({ title: `Smart collections left out (${n(s.smart_skipped.length)})`, rows: [], items: s.smart_skipped.map((x) => `${x.name}: ${x.reason}`) });
  }
  const st = s.stacks;
  out.push({
    title: "Stacks",
    rows: [
      { label: "In the catalog", value: n(st.lr) },
      { label: will("New", "Created"), value: n(st.created) },
      ...(st.kept ? [{ label: "From an earlier import (kept)", value: n(st.kept) }] : []),
      ...(st.skipped ? [{ label: "Skipped (fewer than two photos matched)", value: n(st.skipped), warn: true }] : []),
    ],
  });
  const v = s.virtual_copies;
  if (v.count) {
    out.push({
      title: `Virtual copies not imported (${n(v.count)})`,
      rows: v.in_collections ? [{ label: "Collection entries that were virtual copies", value: n(v.in_collections) }] : [],
      items: v.names,
      more: Math.max(0, v.count - v.names.length),
    });
  }
  if (s.other_collections.length) {
    out.push({ title: "Books, slideshows, prints and web galleries (not imported)", rows: [], items: s.other_collections });
  }
  return out;
}

/** Unmapped files grouped by reason, biggest group first. */
export function unmappedGroups(s: ImportSummary): { reason: string; paths: string[] }[] {
  const by = new Map<string, string[]>();
  for (const u of s.files.unmapped) by.set(u.reason, [...(by.get(u.reason) ?? []), u.path]);
  return [...by].map(([reason, paths]) => ({ reason, paths })).sort((x, y) => y.paths.length - x.paths.length);
}

/** One sentence for the top of the result. */
export function headline(s: ImportSummary): string {
  const f = s.files;
  if (s.dry_run) return `Ready to import ${plural(f.images, "photo")} from ${s.catalog.split(/[\\/]/).pop()}: ${n(f.matched + f.to_index)} found on disk.`;
  return `Imported ${plural(f.images, "photo")}: ${n(f.matched)} matched, ${n(s.marks.changed)} with new marks, ${n(s.keywords.photos)} tagged.`;
}

const DATE = new Intl.DateTimeFormat("en-GB", { day: "numeric", month: "short", year: "numeric" });

/** A saved catalog as a title (its date: backups share one file name) and a line under it. */
export function catalogName(c: Pick<SavedCatalog, "path" | "modified">): { title: string; sub: string } {
  const file = c.path.split(/[\\/]/).pop() ?? c.path;
  return { title: c.modified ? DATE.format(new Date(c.modified * 1000)) : file, sub: file.replace(/\.lrcat$/i, "") };
}

/** The status line under a saved catalog. */
export function catalogStatus(c: SavedCatalog): string {
  if (!c.exists) return "File not reachable now";
  if (c.imported) return `Imported ${DATE.format(new Date(c.imported * 1000))} · ${plural(c.changed ?? 0, "photo")} got marks`;
  return "Not imported";
}

export interface FolderRow {
  folder: ImportFolder;
  /** What the person set for it now: a folder, null to skip, undefined for automatic. */
  choice: string | null | undefined;
  /** Share of its images found, 0 to 100. */
  pct: number;
  text: string;
  warn: boolean;
}

/** A Lightroom folder's line: where its photos are, or what the person chose for it. */
export function folderRow(f: ImportFolder, choices: FolderChoices): FolderRow {
  const choice = f.lr in choices ? choices[f.lr] : undefined;
  const pct = f.images ? Math.round((100 * f.found) / f.images) : 0;
  const wanted = choice === undefined ? "auto" : choice === null ? "skipped" : "chosen";
  const changed = wanted !== f.how;
  let text: string;
  if (choice === null) text = "Skipped";
  else if (typeof choice === "string") text = changed ? `Look in ${choice} (preview again to see matches)` : f.to ?? `Nothing found in ${choice}`;
  else if (changed) text = "Automatic (preview again to see matches)";
  else if (!f.found) text = "Nothing found";
  else text = f.to ?? "Found";
  const rest = f.found - f.to_count;
  if (choice !== null && !changed && f.to && rest > 0) text += ` · and ${n(rest)} elsewhere`;
  return { folder: f, choice, pct, text, warn: choice !== null && !changed && f.found < f.images };
}
