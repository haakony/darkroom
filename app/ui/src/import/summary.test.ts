import { describe, expect, it } from "vitest";
import type { ImportSummary } from "../api/client";
import { catalogName, catalogStatus, folderRow, headline, phaseText, progress, shortPath, summarySections, unmappedGroups } from "./summary";

function summary(dry: boolean): ImportSummary {
  return {
    dry_run: dry,
    catalog: "/home/me/Lightroom/Lightroom Catalog.lrcat",
    version: "1300025",
    roots: [
      { lr_path: "/Volumes/Photos/", path: "/media/photos", on_disk: true, id: 1, status: "reused" },
      { lr_path: "/Volumes/Old/", path: "/Volumes/Old", on_disk: false, id: null, status: "new" },
    ],
    files: {
      images: 1200,
      masters: 1180,
      matched: 1000,
      elsewhere: 0,
      copies: 0,
      to_index: 100,
      missing: 60,
      left_out: 0,
      skipped: 0,
      unsupported: 20,
      not_indexed: 0,
      unmapped: [
        { path: "/Volumes/Old/a.jpg", reason: "missing" },
        { path: "/Volumes/Old/b.jpg", reason: "missing" },
        { path: "/media/photos/c.mov", reason: "unsupported" },
      ],
    },
    folders: [],
    marks: { rated: 300, picked: 40, rejected: 12, labelled: 25, changed: dry ? 0 : 280 },
    unknown_labels: [{ text: "Approved", count: 3 }],
    keywords: { lr: 50, created: 30, existing: 20, photos: 700 },
    albums: { sets: 2, manual: 5, smart: 3, created: 8, reused: 0, photos_added: 400 },
    smart_skipped: [{ name: "Recent", reason: "the rule \"captureTime inLast\" has no equivalent" }],
    stacks: { lr: 10, created: 9, kept: 0, skipped: 1, collapsed: 4 },
    virtual_copies: { count: 3, names: ["IMG_1.CR2 (Copy 1)", "IMG_2.CR2 (Copy 1)"], in_collections: 1, imported: false },
    other_collections: ["Wedding book"],
  };
}

const section = (s: ImportSummary, title: string) => summarySections(s).find((x) => x.title.startsWith(title))!;

describe("import summary", () => {
  it("words a preview as what would happen", () => {
    const s = summary(true);
    expect(headline(s)).toBe("Ready to import 1,200 photos from Lightroom Catalog.lrcat: 1,100 found on disk.");
    const folders = section(s, "Folders").rows;
    expect(folders).toEqual([
      { label: "/media/photos", full: "/media/photos", value: "already in the library", warn: false },
      { label: "/Volumes/Old", full: "/Volumes/Old", value: "not found on this computer", warn: true },
    ]);
    const photos = section(s, "Photos").rows.map((r) => r.label);
    expect(photos).toContain("To index first");
    expect(photos).not.toContain("On disk but not indexed");
    expect(section(s, "Keywords").rows[1]).toEqual({ label: "New", value: "30" });
    expect(section(s, "Ratings").rows.map((r) => r.label)).not.toContain("Photos whose marks changed");
  });

  it("words a result as what happened", () => {
    const s = summary(false);
    expect(headline(s)).toBe("Imported 1,200 photos: 1,000 matched, 280 with new marks, 700 tagged.");
    expect(section(s, "Keywords").rows[1]).toEqual({ label: "Created", value: "30" });
    expect(section(s, "Ratings").rows.at(-1)).toEqual({ label: "Photos whose marks changed", value: "280" });
    expect(section(s, "Photos").rows.find((r) => r.warn)?.label).toBe("Missing on disk (kept as missing photos)");
  });

  it("lists what was left out, with reasons and counts", () => {
    const s = summary(true);
    expect(section(s, "Smart collections left out (1)").items).toEqual(['Recent: the rule "captureTime inLast" has no equivalent']);
    expect(section(s, "Label names").items).toEqual(["“Approved” · 3 photos"]);
    const copies = section(s, "Virtual copies not imported (3)");
    expect([copies.items?.length, copies.more]).toEqual([2, 1]);
    expect(section(s, "Books").items).toEqual(["Wedding book"]);
    expect(section(s, "Stacks").rows.find((r) => r.warn)?.value).toBe("1");
    expect(unmappedGroups(s)).toEqual([
      { reason: "missing", paths: ["/Volumes/Old/a.jpg", "/Volumes/Old/b.jpg"] },
      { reason: "unsupported", paths: ["/media/photos/c.mov"] },
    ]);
    const bare = { ...s, unknown_labels: [], smart_skipped: [], other_collections: [], virtual_copies: { ...s.virtual_copies, count: 0, names: [] } };
    expect(summarySections(bare).map((x) => x.title)).toEqual(["Folders", "Photos", "Ratings, flags and labels", "Keywords", "Collections", "Stacks"]);
  });

  it("shows photos found by name and time, and folders no longer needed", () => {
    const s = summary(true);
    s.roots[1].status = "unused";
    s.files = { ...s.files, elsewhere: 450, copies: 9, missing: 0, left_out: 30 };
    expect(section(s, "Folders").rows[1]).toMatchObject({ value: "not found on this computer (not needed)", warn: false });
    const rows = section(s, "Photos").rows;
    expect(rows.find((r) => r.label.startsWith("Of these, found elsewhere"))?.value).toBe("450");
    expect(rows.find((r) => r.label.startsWith("Extra copies"))?.value).toBe("9");
    expect(rows.find((r) => r.warn)).toEqual({ label: "Not found anywhere (left out)", value: "30", warn: true });
  });

  it("names saved catalogs by date and says whether they were imported", () => {
    const c = { path: "/backup/2025-08-15 1600/Lightroom Catalog-v13-3/Lightroom Catalog-v13-3.lrcat", modified: Date.UTC(2025, 7, 15, 14) / 1000 };
    expect(catalogName(c)).toEqual({ title: "15 Aug 2025", sub: "Lightroom Catalog-v13-3" });
    const saved = { ...c, images: 4887, rated: 259, picked: 415, labelled: 0, imported: null, changed: null, exists: true };
    expect(catalogStatus(saved)).toBe("Not imported");
    expect(catalogStatus({ ...saved, imported: Date.UTC(2026, 11, 3, 12) / 1000, changed: 515 })).toBe("Imported 3 Dec 2026 · 515 photos got marks");
    expect(catalogStatus({ ...saved, exists: false })).toBe("File not reachable now");
  });

  it("words each Lightroom folder by where its photos are and what was chosen", () => {
    const f = { lr: "D:/Lightroom_stuff/2024_04_21_sunde/10840421", images: 208, found: 208, rated: 11, to: "/share/Media/2024/2024_04_21_sunde/10840421", to_count: 162, sample: [1, 2], how: "auto" as const };
    expect(folderRow(f, {})).toMatchObject({ pct: 100, text: "/share/Media/2024/2024_04_21_sunde/10840421 · and 46 elsewhere", warn: false });
    const none = { ...f, found: 0, to: null, to_count: 0 };
    expect(folderRow(none, {})).toMatchObject({ pct: 0, text: "Nothing found", warn: true });
    expect(folderRow(none, { [f.lr]: null })).toMatchObject({ choice: null, text: "Skipped", warn: false });
    expect(folderRow(none, { [f.lr]: "/mnt/x" }).text).toBe("Look in /mnt/x (preview again to see matches)");
    const chosen = { ...f, how: "chosen" as const, to: "/mnt/x", to_count: 208 };
    expect(folderRow(chosen, { [f.lr]: "/mnt/x" }).text).toBe("/mnt/x");
    expect(folderRow(chosen, {}).text).toBe("Automatic (preview again to see matches)");
  });

  it("shortens long folder paths from the start", () => {
    expect(shortPath("/media/photos")).toBe("/media/photos");
    expect(shortPath("/tmp/claude-1000/some-very-long-session-folder/w-map/lrfix/Photos", 30)).toBe("…/w-map/lrfix/Photos");
    expect(shortPath("C:\\Users\\me\\Pictures\\Lightroom\\2019\\Trip\\", 24)).toBe("…\\Lightroom\\2019\\Trip\\");
    expect(shortPath("/" + "x".repeat(60), 20)).toBe("…" + "x".repeat(19));
  });

  it("describes progress per phase", () => {
    expect(phaseText({ phase: "read", done: 0, total: 1, dry_run: true })).toBe("Reading the Lightroom catalog…");
    expect(phaseText({ phase: "index", done: 2, total: 5, dry_run: false })).toBe("Indexing folders: 2 of 5 done");
    expect(phaseText({ phase: "apply", done: 1, total: 7, dry_run: true })).toBe("Checking folders (2 of 7)");
    expect(phaseText({ phase: "apply", done: 6, total: 7, dry_run: false })).toBe("Applying finishing (7 of 7)");
    expect(progress({ phase: "read", done: 0, total: 1 })).toBe(0);
    expect(progress({ phase: "index", done: 1, total: 2 })).toBeCloseTo(0.45);
    expect(progress({ phase: "apply", done: 0, total: 0 })).toBeCloseTo(0.7);
    expect(progress({ phase: "done", done: 0, total: 0 })).toBe(1);
  });
});
