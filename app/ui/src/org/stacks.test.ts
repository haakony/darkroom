import { describe, expect, it } from "vitest";
import type { ViewData } from "../api/client";
import { bandOf, bandPart, memberCandidates, unfold } from "./stacks";

const u32 = (a: number[]) => Uint32Array.from(a);

// Ids 10..15 in two sections; 11 tops a stack of 3, 14 a stack of 2.
const base: ViewData = {
  count: 6,
  sections: [
    { start: 0, count: 3, label: "a" },
    { start: 3, count: 3, label: "b" },
  ],
  ids: u32([10, 11, 12, 13, 14, 15]),
  info: u32([0, 1, 2, 3, 4, 5]),
  aspect: u32([1500, 1500, 1500, 1500, 1500, 1500]),
  stack: u32([0, 3, 0, 0, 2, 0]),
  burst: u32([0, 1, 1, 3, 4, 4]),
};

describe("unfolding stacks", () => {
  it("inserts members after their top and shifts later sections", () => {
    const { view, bands } = unfold(base, [
      { top: 14, ids: [40], info: [9], aspect: [667] },
      { top: 11, ids: [20, 21], info: [7, 8], aspect: [1000, 2000] },
    ]);
    expect([...view.ids]).toEqual([10, 11, 20, 21, 12, 13, 14, 40, 15]);
    expect([...view.info]).toEqual([0, 1, 7, 8, 2, 3, 4, 9, 5]);
    expect([...view.aspect!]).toEqual([1500, 1500, 1000, 2000, 1500, 1500, 1500, 667, 1500]);
    expect([...view.stack!]).toEqual([0, 3, 3, 3, 0, 0, 2, 2, 0]);
    expect(view.sections).toEqual([
      { start: 0, count: 5, label: "a" },
      { start: 5, count: 4, label: "b" },
    ]);
    expect(bands).toEqual([
      { start: 1, end: 4 },
      { start: 6, end: 8 },
    ]);
    expect(view.count).toBe(9);
  });

  it("moves burst starts with the photos they point at", () => {
    const { view } = unfold(base, [{ top: 11, ids: [20], info: [0], aspect: [1500] }]);
    expect([...view.burst!]).toEqual([0, 1, 2, 1, 4, 5, 5]);
  });

  it("leaves the view alone when nothing unfolds", () => {
    expect(unfold(base, []).view).toBe(base);
    expect(unfold(base, [{ top: 99, ids: [1], info: [0], aspect: [0] }]).view).toBe(base);
    expect([...base.ids]).toEqual([10, 11, 12, 13, 14, 15]);
  });

  it("names the parts of each band", () => {
    const bands = [
      { start: 1, end: 4 },
      { start: 6, end: 7 },
    ];
    expect([0, 1, 2, 3, 4, 6].map((i) => bandPart(bands, i))).toEqual([null, "start", "mid", "end", null, "only"]);
    expect(bandOf(bands, 2)).toEqual({ start: 1, end: 4 });
    expect(bandOf(bands, 5)).toBeUndefined();
  });
});

describe("finding members", () => {
  it("looks nearest first at neighbours of the same stack size", () => {
    const full: ViewData = { ...base, ids: u32([10, 11, 12, 13, 14, 15]), stack: u32([3, 3, 0, 3, 2, 3]) };
    expect(memberCandidates(full, 11, 3)).toEqual([0, 3, 5]);
    expect(memberCandidates(full, 11, 3, 1)).toEqual([0]);
    expect(memberCandidates(full, 99, 3)).toEqual([]);
  });
});
