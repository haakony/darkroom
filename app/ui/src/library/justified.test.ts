import { describe, expect, it } from "vitest";
import { anchorTop, boxOf, dayTitle, itemsIn, stepIn } from "./geometry";
import { aspectAt, computeJustified, isFirstRow, rowAt, rowOfIndex, visibleJustified } from "./justified";

const cells = (items: ReturnType<typeof visibleJustified>) => items.flatMap((i) => (i.kind === "cell" ? [i] : []));
const asp = (xs: number[]) => Uint32Array.from(xs, (x) => Math.round(x * 1000));

describe("justified rows", () => {
  // Width 600, no padding: four 1.5 photos at height 100 fill 600 exactly.
  const sections = [
    { start: 0, count: 6, label: "2025-10-26" },
    { start: 6, count: 3, label: "2025-10-27" },
  ];
  const l = computeJustified(sections, asp([1.5, 1.5, 1.5, 1.5, 1, 2, 1.5, 1.5, 0.5]), 600, 100, 20, 0);

  it("breaks rows where the fitted height is nearest the target and fills the width", () => {
    expect(l.rows).toBe(3);
    expect(Array.from(l.rowStart.subarray(0, l.rows))).toEqual([0, 4, 6]);
    expect(l.rowH[0]).toBe(100);
    expect(l.rowH[1]).toBe(100);
    const row0 = cells(visibleJustified(l, 20, 100)).filter((c) => c.top === 20);
    expect(row0.reduce((a, c) => a + c.width, 0)).toBeCloseTo(600);
    expect(row0.map((c) => c.left)).toEqual([0, 150, 300, 450]);
  });

  it("keeps the last row of a section at the target height instead of stretching it", () => {
    expect(l.rowH[2]).toBe(100);
    const last = cells(visibleJustified(l, 0, 1000)).filter((c) => c.index >= 6);
    expect(last.reduce((a, c) => a + c.width, 0)).toBeCloseTo(350);
  });

  it("starts each section on a new row below its header", () => {
    expect(Array.from(l.tops)).toEqual([0, 220]);
    expect(Array.from(l.rowTop.subarray(0, l.rows))).toEqual([20, 120, 240]);
    expect(l.total).toBe(340);
    expect(isFirstRow(l, 5)).toBe(false);
    expect(isFirstRow(l, 7)).toBe(true);
    expect(anchorTop(l, 7)).toBe(220);
    expect(anchorTop(l, 5)).toBe(120);
  });

  it("returns headers and rows overlapping the viewport only", () => {
    const items = itemsIn(l, 215, 30);
    expect(items[0]).toEqual({ kind: "header", section: 1, top: 220 });
    expect(cells(items).map((c) => c.index)).toEqual([4, 5, 6, 7, 8]);
    expect(rowAt(l, 119.5)).toBe(0);
    expect(rowAt(l, 120)).toBe(1);
    expect(rowOfIndex(l, 8)).toBe(2);
  });

  it("drops the overflowing photo when the row is closer to the target without it", () => {
    // Three 1.5 photos fit at 133; adding a fourth 1.5 gives 100: target 120 is nearer 133.
    const r = computeJustified([{ start: 0, count: 8, label: "" }], asp(Array(8).fill(1.5)), 600, 120, 0, 0);
    expect(r.rowStart[1]).toBe(3);
    expect(r.rowH[0]).toBeCloseTo(133.33, 1);
  });

  it("counts padding into every box", () => {
    const r = computeJustified([{ start: 0, count: 4, label: "" }], asp([1.5, 1.5, 1.5, 1.5]), 632, 108, 0, 4);
    expect(r.rowH[0]).toBeCloseTo(108);
    expect(boxOf(r, 0).height).toBeCloseTo(108);
    const row = cells(visibleJustified(r, 0, 100));
    expect(row.reduce((a, c) => a + c.width, 0)).toBeCloseTo(632);
  });

  it("treats unknown and extreme shapes sanely", () => {
    expect(aspectAt(undefined, 0)).toBe(1.5);
    expect(aspectAt(asp([0]), 0)).toBe(1.5);
    expect(aspectAt(asp([12]), 0)).toBe(4);
    expect(aspectAt(asp([0.1]), 0)).toBe(0.33);
  });

  it("steps by arrow keys to the nearest photo in the next row, across sections", () => {
    expect(stepIn(l, 9, 0, "ArrowDown")).toBe(4);
    expect(stepIn(l, 9, 1, "ArrowDown")).toBe(5);
    expect(stepIn(l, 9, 3, "ArrowDown")).toBe(5);
    expect(stepIn(l, 9, 5, "ArrowDown")).toBe(7);
    expect(stepIn(l, 9, 6, "ArrowUp")).toBe(4);
    expect(stepIn(l, 9, 0, "ArrowUp")).toBe(0);
    expect(stepIn(l, 9, 8, "ArrowDown")).toBe(8);
    expect(stepIn(l, 9, 8, "ArrowRight")).toBe(8);
    expect(stepIn(l, 9, 4, "ArrowLeft")).toBe(3);
  });

  it("lays out a million photos in many sections quickly and finds any row by offset", () => {
    const n = 1_000_000;
    const a = new Uint32Array(n);
    for (let i = 0; i < n; i++) a[i] = [1500, 667, 1333, 1000, 1778][i % 5];
    const secs = Array.from({ length: 2000 }, (_, s) => ({ start: s * 500, count: 500, label: `d${s}` }));
    const t0 = performance.now();
    const big = computeJustified(secs, a, 1400, 160);
    const ms = performance.now() - t0;
    expect(ms).toBeLessThan(500);
    expect(big.rows).toBeGreaterThan(n / 12);
    const v = itemsIn(big, big.total - 900, 900);
    expect(cells(v).at(-1)?.index).toBe(n - 1);
    const mid = itemsIn(big, big.total / 2, 900);
    const first = cells(mid)[0];
    expect(boxOf(big, first.index).top).toBe(first.top);
    for (const c of cells(mid)) expect(c.height).toBeLessThan(160 * 1.6);
  });
});

describe("day headers", () => {
  it("spells out the date", () => {
    expect(dayTitle("2025-10-26")).toBe("Sunday 26 October 2025");
    expect(dayTitle("★★")).toBe("★★");
  });
});
