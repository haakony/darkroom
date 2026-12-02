import { describe, expect, it } from "vitest";
import { cellTop, computeLayout, step, visibleItems } from "./layout";
import { applyChange, changeForKey, flag, label, rating } from "./marks";

const sections = [
  { start: 0, count: 5, label: "2024-01-01" },
  { start: 5, count: 2, label: "2024-01-02" },
  { start: 7, count: 7, label: "2024-01-03" },
];

describe("layout", () => {
  const l = computeLayout(sections, 300, 100, 20);

  it("stacks sections with header rows", () => {
    expect(l.cols).toBe(3);
    expect(Array.from(l.tops)).toEqual([0, 220, 340]);
    expect(l.total).toBe(340 + 20 + 300);
    expect(cellTop(l, 4)).toBe(120);
    expect(cellTop(l, 13)).toBe(560);
  });

  it("returns only what overlaps the viewport", () => {
    const items = visibleItems(l, 230, 100);
    const cells = items.filter((i) => i.kind === "cell").map((i) => (i.kind === "cell" ? i.index : -1));
    expect(items[0]).toEqual({ kind: "header", section: 1, top: 220 });
    expect(cells).toEqual([5, 6]);
    expect(visibleItems(l, 350, 20).map((i) => i.kind)).toEqual(["header", "cell", "cell", "cell"]);
  });

  it("handles a million photos in one section without allocating per photo", () => {
    const big = computeLayout([{ start: 0, count: 1_000_000, label: "" }], 1200, 150);
    expect(big.total).toBe(Math.ceil(1_000_000 / 8) * 150);
    const v = visibleItems(big, big.total - 800, 800);
    expect(v.length).toBe(48);
    expect(v.at(-1)).toMatchObject({ index: 999_999 });
  });

  it("moves across section edges keeping the column", () => {
    expect(step(l, 14, 1, "ArrowDown")).toBe(4);
    expect(step(l, 14, 4, "ArrowDown")).toBe(6);
    expect(step(l, 14, 2, "ArrowDown")).toBe(4);
    expect(step(l, 14, 6, "ArrowUp")).toBe(4);
    expect(step(l, 14, 7, "ArrowUp")).toBe(5);
    expect(step(l, 14, 13, "ArrowRight")).toBe(13);
  });
});

describe("marks", () => {
  it("packs like the Rust side", () => {
    const info = ((3 | (1 << 3) | (2 << 5)) << 24 | 0x123456) >>> 0;
    expect([rating(info), flag(info), label(info)]).toEqual([3, "pick", 2]);
    const next = applyChange(info, { flag: "reject", rating: 5 });
    expect([rating(next), flag(next), label(next), next & 0xffffff]).toEqual([5, "reject", 2, 0x123456]);
  });

  it("maps Lightroom keys and toggles labels", () => {
    expect(changeForKey("4", 0)).toEqual({ rating: 4 });
    expect(changeForKey("x", 0)).toEqual({ flag: "reject" });
    const red = applyChange(0, { label: 1 });
    expect(changeForKey("6", red)).toEqual({ label: 0 });
    expect(changeForKey("7", red)).toEqual({ label: 2 });
  });
});
