import { describe, expect, it } from "vitest";
import type { Filter } from "../api/client";
import { filterToRules, newRule, rulesToFilter, type Rule } from "./smart";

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
