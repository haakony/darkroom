import { describe, expect, it } from "vitest";
import { centerOffset, clampCenter, fitRect, pan, stripWindow, surveyGrid, tierSize, zoomAt, zoomOrigin } from "./geometry";
import { compareStep, exposureText, firstCandidate, isAppKey, surveyIndices } from "./picks";

describe("zoom at the pointer", () => {
  const W = 1000;
  const H = 500;
  const fit = fitRect(W, H, 2); // fills the box: 1000 x 500 at (0, 0)
  const zw = 3000;
  const zh = 1500;

  it("fits and centres an image", () => {
    expect(fit).toEqual({ x: 0, y: 0, w: 1000, h: 500 });
    expect(fitRect(1000, 500, 1)).toEqual({ x: 250, y: 0, w: 500, h: 500 });
  });

  it("cuts tier sizes by the long edge", () => {
    expect(tierSize(1.5, 3000)).toEqual({ w: 3000, h: 2000 });
    expect(tierSize(0.5, 3000)).toEqual({ w: 1500, h: 3000 });
  });

  it("keeps the image point under the pointer in place", () => {
    const px = 600;
    const py = 200;
    const z = zoomAt(px, py, W, H, fit, zw, zh);
    const o = zoomOrigin(z, W, H, zw, zh);
    // pointer was over image point (0.6, 0.4); it must still be under the pointer
    expect(o.x + 0.6 * zw).toBeCloseTo(px);
    expect(o.y + 0.4 * zh).toBeCloseTo(py);
  });

  it("clamps at the edges so no empty border shows", () => {
    const z = zoomAt(0, 0, W, H, fit, zw, zh);
    expect(zoomOrigin(z, W, H, zw, zh)).toEqual({ x: 0, y: 0 });
    expect(clampCenter(0.99, W, zw)).toBeCloseTo(1 - 500 / 3000);
  });

  it("centres an image smaller than the view", () => {
    expect(clampCenter(0.1, 1000, 800)).toBe(0.5);
  });

  it("pans by screen pixels", () => {
    const z = pan({ on: true, cx: 0.5, cy: 0.5 }, 300, 0, W, H, zw, zh);
    expect(z.cx).toBeCloseTo(0.4);
    expect(z.cy).toBe(0.5);
  });
});

describe("filmstrip window", () => {
  it("renders only the visible cells plus overscan, even for a million photos", () => {
    expect(stripWindow(0, 800, 100, 1_000_000)).toEqual({ first: 0, last: 10 });
    const w = stripWindow(50_000_000, 800, 100, 1_000_000);
    expect(w).toEqual({ first: 499_998, last: 500_010 });
    expect(w.last - w.first).toBeLessThan(20);
  });

  it("clamps to the strip's ends", () => {
    expect(stripWindow(0, 800, 100, 3)).toEqual({ first: 0, last: 3 });
  });

  it("centres the focus", () => {
    expect(centerOffset(500, 100, 800, 1_000_000)).toBe(50_050 - 400);
    expect(centerOffset(0, 100, 800, 1_000_000)).toBe(0);
    expect(centerOffset(9, 100, 800, 10)).toBe(200);
  });
});

describe("survey grid", () => {
  it("lays out six landscape photos as 3 x 2 on a wide screen", () => {
    const g = surveyGrid(Array(6).fill(1.5), 1600, 900);
    expect([g.cols, g.rows]).toEqual([3, 2]);
  });

  it("lays out portraits in one row when they fit better", () => {
    expect(surveyGrid(Array(4).fill(0.66), 1600, 900).cols).toBe(4);
  });

  it("uses one cell for one photo", () => {
    expect(surveyGrid([1.5], 1600, 900)).toMatchObject({ cols: 1, rows: 1 });
  });
});

describe("survey and compare picks", () => {
  it("surveys the selection, or focus and its neighbours", () => {
    expect(surveyIndices([3, 9, 20], 9, 100)).toEqual([3, 9, 20]);
    expect(surveyIndices([], 50, 100)).toEqual([48, 49, 50, 51, 52, 53]);
    expect(surveyIndices([], 0, 100)).toEqual([0, 1, 2, 3, 4, 5]);
    expect(surveyIndices([], 99, 100)).toEqual([94, 95, 96, 97, 98, 99]);
  });

  it("caps a huge selection to the run around the focus", () => {
    const sel = Array.from({ length: 1000 }, (_, i) => i * 2);
    const s = surveyIndices(sel, 1000, 2000, 10);
    expect(s).toHaveLength(10);
    expect(s).toContain(1000);
  });

  it("steps the candidate through the selection, skipping the select", () => {
    expect(firstCandidate([2, 5, 8], 5, 100)).toBe(8);
    expect(compareStep([2, 5, 8], 5, 8, 100, 1)).toBe(2);
    expect(compareStep([2, 5, 8], 5, 2, 100, -1)).toBe(8);
    expect(compareStep([2, 5, 8], 5, 8, 100, -1)).toBe(2);
  });

  it("steps through the view when nothing else is selected", () => {
    expect(firstCandidate([], 5, 100)).toBe(6);
    expect(compareStep([], 5, 4, 100, 1)).toBe(6);
    expect(compareStep([5], 99, 98, 100, 1)).toBe(5);
    expect(firstCandidate([], 99, 100)).toBe(0);
  });
});

describe("overlay and keys", () => {
  it("writes the exposure line from what the photo has", () => {
    expect(exposureText({ iso: 400, aperture: 2.8, shutter: 0.004, focal: 50 })).toBe("ISO 400 · f/2.8 · 1/250 s · 50 mm");
    expect(exposureText({ shutter: 2, iso: null })).toBe("2 s");
    expect(exposureText({})).toBe("");
  });

  it("leaves mode, panel and modified keys to App", () => {
    for (const key of ["g", "E", "c", "n", "b", "Tab"]) expect(isAppKey({ key })).toBe(true);
    expect(isAppKey({ key: "z", ctrlKey: true })).toBe(true);
    for (const key of ["p", "x", "1", " ", "ArrowLeft", "i", "Escape", "a"]) expect(isAppKey({ key })).toBe(false);
  });
});
