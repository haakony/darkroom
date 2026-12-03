import { describe, expect, it } from "vitest";
import type { Filter } from "../api/client";
import { dayToSeconds, filterToRules, filterToSmart, newRule, rulesToFilter, secondsToDay, smartToFilter, type Rule } from "./smart";

describe("smart album rules", () => {
  it("turns rules into a filter", () => {
    const rules: Rule[] = [
      { kind: "rating", op: "atLeast", value: 4 },
      { kind: "flag", values: ["pick"] },
      { kind: "label", values: [0, 2] },
      { kind: "keyword", ids: [3, 9], mode: "all" },
      { kind: "folder", id: 12, recursive: false },
      { kind: "album", id: 5 },
      { kind: "text", value: "  lofoten " },
      { kind: "missing", value: false },
    ];
    expect(rulesToFilter(rules)).toEqual({
      rating_min: 4,
      flags: ["pick"],
      labels: [0, 2],
      keywords: [3, 9],
      keywords_mode: "all",
      folder: 12,
      recursive: false,
      album: 5,
      text: "lofoten",
      missing: false,
    });
  });

  it("maps every rating operator", () => {
    expect(rulesToFilter([{ kind: "rating", op: "atMost", value: 2 }])).toEqual({ rating_max: 2 });
    expect(rulesToFilter([{ kind: "rating", op: "exactly", value: 3 }])).toEqual({ rating_min: 3, rating_max: 3 });
    expect(rulesToFilter([{ kind: "rating", op: "between", value: 4, max: 2 }])).toEqual({ rating_min: 2, rating_max: 4 });
  });

  it("drops rules left empty", () => {
    expect(rulesToFilter([newRule("keyword"), newRule("text"), { kind: "flag", values: [] }])).toEqual({});
  });

  it("round-trips filters, leaving out view-only fields", () => {
    const filters: Filter[] = [
      { rating_min: 5 },
      { rating_min: 2, rating_max: 4, flags: ["reject"] },
      { rating_min: 3, rating_max: 3 },
      { keywords: [1], folder: 4 },
      { album: 7, missing: true, text: "x" },
    ];
    for (const f of filters) expect(rulesToFilter(filterToRules(f))).toEqual(f);
    expect(filterToRules({ collapse_stacks: true, rating_min: 0, rating_max: 5 })).toEqual([]);
  });

  it("reads keyword mode and folder recursion back", () => {
    expect(filterToRules({ keywords: [2], keywords_mode: "all", folder: 3, recursive: false })).toEqual([
      { kind: "keyword", ids: [2], mode: "all" },
      { kind: "folder", id: 3, recursive: false },
    ]);
  });
});

describe("capture date, camera, keyword is not, location and match any", () => {
  const day = (d: string) => Date.UTC(+d.slice(0, 4), +d.slice(5, 7) - 1, +d.slice(8, 10)) / 1000;

  it("turns the new rules into filter fields", () => {
    const rules: Rule[] = [
      { kind: "date", from: "2024-06-01", to: "2024-06-30" },
      { kind: "camera", value: " X-T5 " },
      { kind: "keywordNot", ids: [4, 8] },
      { kind: "location", value: false },
      { kind: "area", bbox: [5, 60, 7, 63] },
    ];
    expect(rulesToFilter(rules)).toEqual({
      time_min: day("2024-06-01"),
      time_max: day("2024-06-30") + 86_399,
      camera: "X-T5",
      keywords_not: [4, 8],
      has_gps: false,
      bbox: [5, 60, 7, 63],
    });
    expect(rulesToFilter([{ kind: "date", from: "", to: "2020-01-02" }])).toEqual({ time_max: day("2020-01-02") + 86_399 });
    expect(rulesToFilter([newRule("date"), newRule("camera"), newRule("keywordNot")])).toEqual({});
  });

  it("reads them back, days from either end of the range", () => {
    const f: Filter = { time_min: day("2023-12-31"), time_max: day("2024-01-05") + 86_399, camera: "iPhone", keywords_not: [3], has_gps: true, bbox: [1, 2, 3, 4] };
    expect(filterToRules(f)).toEqual([
      { kind: "keywordNot", ids: [3] },
      { kind: "date", from: "2023-12-31", to: "2024-01-05" },
      { kind: "camera", value: "iPhone" },
      { kind: "location", value: true },
      { kind: "area", bbox: [1, 2, 3, 4] },
    ]);
    expect(rulesToFilter(filterToRules(f))).toEqual(f);
    expect(dayToSeconds("2024-02-30x")).toBeUndefined();
    expect(secondsToDay(day("1999-07-04") + 3600)).toBe("1999-07-04");
  });

  it("drops view-only stack fields", () => {
    expect(filterToRules({ stack: 3, collapse_stacks: true })).toEqual([]);
    expect(filterToSmart({ stack: 3, rating_min: 2 })).toEqual({ match: "all", rules: [{ kind: "rating", op: "atLeast", value: 2 }], kept: {} });
  });

  it("matches any rule as one sub-filter each, kinds may repeat", () => {
    const rules: Rule[] = [
      { kind: "camera", value: "Canon" },
      { kind: "camera", value: "Nikon" },
      { kind: "rating", op: "exactly", value: 3 },
      { kind: "text", value: " " },
    ];
    const f = smartToFilter("any", rules);
    expect(f).toEqual({ any: [{ camera: "Canon" }, { camera: "Nikon" }, { rating_min: 3, rating_max: 3 }] });
    expect(filterToSmart(f)).toEqual({ match: "any", rules: rules.slice(0, 3), kept: {} });
    expect(smartToFilter("all", rules.slice(1))).toEqual({ camera: "Nikon", rating_min: 3, rating_max: 3 });
    expect(smartToFilter("any", [newRule("keyword")])).toEqual({});
  });

  it("keeps an any it cannot show and saves it back", () => {
    const f: Filter = { flags: ["pick"], any: [{ camera: "a", rating_min: 2 }, { labels: [1] }] };
    const s = filterToSmart(f);
    expect(s).toEqual({ match: "all", rules: [{ kind: "flag", values: ["pick"] }], kept: { any: f.any } });
    expect(smartToFilter(s.match, s.rules, s.kept)).toEqual(f);
    expect(filterToSmart({ any: [] }).kept).toEqual({ any: [] });
  });
});

describe("person rule", () => {
  it("round-trips a person through rules, the editor and match any", () => {
    expect(rulesToFilter([{ kind: "person", id: 7 }])).toEqual({ person: 7 });
    expect(rulesToFilter([newRule("person")])).toEqual({});
    expect(newRule("person", 0, 0, 4)).toEqual({ kind: "person", id: 4 });
    const f: Filter = { person: 7, rating_min: 3 };
    const s = filterToSmart(f);
    expect(s.rules).toContainEqual({ kind: "person", id: 7 });
    expect(smartToFilter(s.match, s.rules, s.kept)).toEqual(f);
    const any = smartToFilter("any", [{ kind: "person", id: 7 }, { kind: "person", id: 9 }]);
    expect(any).toEqual({ any: [{ person: 7 }, { person: 9 }] });
    expect(filterToSmart(any).match).toBe("any");
  });
});
