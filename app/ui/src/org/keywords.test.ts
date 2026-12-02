import { describe, expect, it } from "vitest";
import type { Keyword } from "../api/org";
import { chipCounts, cleanPath, exactMatch, keywordPaths, keywordTree, suggest, toggleAdds } from "./keywords";

const list: Keyword[] = [
  { id: 1, parent: null, name: "places", count: 0 },
  { id: 2, parent: 1, name: "Norway", count: 4 },
  { id: 3, parent: 2, name: "Lofoten", count: 2 },
  { id: 4, parent: 2, name: "Oslo", count: 1 },
  { id: 5, parent: null, name: "people", count: 0 },
  { id: 6, parent: 5, name: "Nora", count: 3 },
  { id: 7, parent: null, name: "snow", count: 5 },
];
const paths = keywordPaths(list);

describe("keyword paths", () => {
  it("joins levels with slashes", () => {
    expect(paths.get(3)).toBe("places/Norway/Lofoten");
    expect(paths.get(7)).toBe("snow");
  });

  it("cleans typed paths", () => {
    expect(cleanPath(" places / Norway//Lofoten ")).toBe("places/Norway/Lofoten");
  });

  it("finds exact paths case-insensitively", () => {
    expect(exactMatch("Places/norway", paths)).toBe(2);
    expect(exactMatch("places/Sweden", paths)).toBeUndefined();
  });
});

describe("suggestions", () => {
  it("ranks a level starting with the query above a substring", () => {
    const s = suggest("no", paths).map((x) => x.path);
    expect(s.slice(0, 2)).toEqual(["people/Nora", "places/Norway"]);
    expect(s).toContain("snow");
    expect(s.indexOf("snow")).toBeGreaterThan(s.indexOf("places/Norway"));
  });

  it("prefers whole words inside a level over parts of words", () => {
    const p = keywordPaths([
      { id: 1, parent: null, name: "Peru city 10", count: 0 },
      { id: 2, parent: null, name: "Chile city 1", count: 0 },
      { id: 3, parent: null, name: "velocity 1x", count: 0 },
    ]);
    expect(suggest("city 1", p).map((x) => x.path)).toEqual(["Chile city 1", "Peru city 10", "velocity 1x"]);
  });

  it("prefers the keyword itself over children that match through a parent", () => {
    const s = suggest("norway", paths).map((x) => x.path);
    expect(s[0]).toBe("places/Norway");
    expect(s).toContain("places/Norway/Lofoten");
  });

  it("matches typed paths level by level", () => {
    expect(suggest("norway/lo", paths).map((x) => x.path)).toEqual(["places/Norway/Lofoten", "places/Norway/Oslo"]);
    expect(suggest("places/os", paths).map((x) => x.path)).toEqual([]);
    expect(suggest("places/norway/os", paths).map((x) => x.path)).toEqual(["places/Norway/Oslo"]);
  });

  it("returns nothing for blank queries and respects the limit", () => {
    expect(suggest("  ", paths)).toEqual([]);
    expect(suggest("o", paths, 2)).toHaveLength(2);
  });
});

describe("chips", () => {
  it("counts each keyword across the selection", () => {
    const chips = chipCounts([[2, 7], [2], [2, 6, 6]], paths);
    expect(chips).toEqual([
      { id: 2, n: 3, m: 3 },
      { id: 6, n: 1, m: 3 },
      { id: 7, n: 1, m: 3 },
    ]);
  });

  it("toggles: add when some lack it, remove when all have it", () => {
    const chips = chipCounts([[2, 7], [2]]);
    expect(toggleAdds(chips, 2, 2)).toBe(false);
    expect(toggleAdds(chips, 7, 2)).toBe(true);
    expect(toggleAdds(chips, 3, 2)).toBe(true);
  });
});

describe("tree", () => {
  it("nests keywords and sums counts as an upper bound", () => {
    const t = keywordTree(list);
    expect(t.map((n) => n.k.name)).toEqual(["places", "people", "snow"]);
    expect(t[0].sum).toBe(7);
    expect(t[0].kids[0].kids.map((n) => n.k.name)).toEqual(["Lofoten", "Oslo"]);
  });
});
