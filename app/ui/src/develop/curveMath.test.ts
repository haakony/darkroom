import { describe, expect, it } from "vitest";
import { addPoint, curvePath, GAP, hitPoint, isLinear, movePoint, removePoint, spline } from "./curveMath";
import type { Point } from "./doc";

const line: Point[] = [
  [0, 0],
  [1, 1],
];

describe("tone curve editing", () => {
  it("evaluates the identity and a monotone S without overshoot", () => {
    const f = spline(line);
    expect(f(0.3)).toBeCloseTo(0.3, 5);
    const s = spline([
      [0, 0],
      [0.25, 0.15],
      [0.75, 0.85],
      [1, 1],
    ]);
    let prev = 0;
    for (let x = 0; x <= 1; x += 0.01) {
      expect(s(x)).toBeGreaterThanOrEqual(prev - 1e-9);
      prev = s(x);
    }
    expect(s(0.25)).toBeCloseTo(0.15, 5);
  });

  it("adds a point on the curve in x order", () => {
    const { points, index } = addPoint(line, 0.5);
    expect(index).toBe(1);
    expect(points[1][0]).toBe(0.5);
    expect(points[1][1]).toBeCloseTo(0.5, 5);
    const again = addPoint(points, 0.25, 0.4);
    expect(again.index).toBe(1);
    expect(again.points.map((p) => p[0])).toEqual([0, 0.25, 0.5, 1]);
  });

  it("refuses a point too close to another", () => {
    expect(addPoint(line, GAP / 2).index).toBe(-1);
    expect(addPoint([[0, 0], [0.5, 0.5], [1, 1]], 0.5 + GAP / 3).index).toBe(-1);
  });

  it("keeps a moved point between its neighbours and inside the box", () => {
    const pts: Point[] = [
      [0, 0],
      [0.4, 0.4],
      [0.6, 0.6],
      [1, 1],
    ];
    expect(movePoint(pts, 1, 0.9, 1.4)[1]).toEqual([0.6 - GAP, 1]);
    expect(movePoint(pts, 2, 0.1, -1)[2]).toEqual([0.4 + GAP, 0]);
    expect(movePoint(pts, 0, -0.2, 0.1)[0]).toEqual([0, 0.1]);
    expect(movePoint(pts, 3, 0.95, 0.8)[3]).toEqual([0.95, 0.8]);
  });

  it("removes inner points only", () => {
    const pts = addPoint(line, 0.5).points;
    expect(removePoint(pts, 1)).toEqual(line);
    expect(removePoint(pts, 0)).toBe(pts);
    expect(isLinear(removePoint(pts, 1))).toBe(true);
  });

  it("hits the nearest point within the radius", () => {
    const pts = addPoint(line, 0.5).points;
    expect(hitPoint(pts, 0.52, 0.49, 0.05)).toBe(1);
    expect(hitPoint(pts, 0.3, 0.7, 0.05)).toBe(-1);
    expect(curvePath(line, 100, 2)).toBe("M0.0,100.0L50.0,50.0L100.0,0.0");
  });
});
