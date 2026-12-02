import { describe, expect, it } from "vitest";
import { aspectRatio, dragHandle, fits, fitToImage, FULL, quad, setAngle, setAspect } from "./crop";

const A = 1.5; // a 3:2 landscape image
const ratioOf = (c: { w: number; h: number }) => (c.w * A) / c.h;

describe("crop geometry", () => {
  it("the full frame fits upright and not once turned", () => {
    expect(fits(FULL, A)).toBe(true);
    expect(fits({ ...FULL, angle: 5 }, A)).toBe(false);
  });

  it("straightening shrinks the crop about its centre until it fits", () => {
    const c = setAngle(FULL, 10, A);
    expect(c.angle).toBe(10);
    expect(fits(c, A)).toBe(true);
    expect(c.x + c.w / 2).toBeCloseTo(0.5, 6);
    expect(ratioOf(c)).toBeCloseTo(A, 6);
    expect(c.w).toBeLessThan(1);
    // a corner touches the image edge: the crop is as large as it can be
    const q = quad(c, A);
    const touch = q.some(([x, y]) => Math.abs(x) < 1e-6 || Math.abs(x - A) < 1e-6 || Math.abs(y) < 1e-6 || Math.abs(y - 1) < 1e-6);
    expect(touch).toBe(true);
    expect(setAngle(FULL, 90, A).angle).toBe(45);
  });

  it("aspect presets follow the crop's orientation", () => {
    expect(aspectRatio("4:5", A, FULL)).toBeCloseTo(5 / 4);
    expect(aspectRatio("4:5", A, { x: 0.4, y: 0, w: 0.2, h: 1, angle: 0 })).toBeCloseTo(4 / 5);
    expect(aspectRatio("original", A, FULL)).toBe(A);
    expect(aspectRatio("free", A, FULL)).toBeNull();
    const sq = setAspect(FULL, 1, A);
    expect(sq.h).toBeCloseTo(1);
    expect(sq.w).toBeCloseTo(1 / A);
    expect(sq.x).toBeCloseTo((1 - 1 / A) / 2);
  });

  it("drags an edge freely and stops at the image edge", () => {
    const c = { x: 0.2, y: 0.2, w: 0.5, h: 0.5, angle: 0 };
    const e = dragHandle(c, "e", 0.15, 0, null, A);
    expect(e.w * A).toBeCloseTo(0.5 * A + 0.15);
    expect(e.x).toBeCloseTo(0.2);
    expect(e.h).toBeCloseTo(0.5);
    const far = dragHandle(c, "e", 5, 0, null, A);
    expect(far.x + far.w).toBeCloseTo(1, 5);
    const nw = dragHandle(c, "nw", -2, -2, null, A);
    expect(nw.x).toBeCloseTo(0, 5);
    expect(nw.y).toBeCloseTo(0, 5);
    expect(nw.x + nw.w).toBeCloseTo(0.7);
  });

  it("keeps the aspect locked on corner and edge drags", () => {
    const c = setAspect({ x: 0.2, y: 0.2, w: 0.4, h: 0.4, angle: 0 }, 1, A);
    const se = dragHandle(c, "se", 0.05, 0.2, 1, A);
    expect(ratioOf(se)).toBeCloseTo(1, 6);
    expect(se.x).toBeCloseTo(c.x);
    expect(se.y).toBeCloseTo(c.y);
    const n = dragHandle(c, "n", 0, -0.1, 1, A);
    expect(ratioOf(n)).toBeCloseTo(1, 6);
    expect(n.y + n.h).toBeCloseTo(c.y + c.h);
    const big = dragHandle(c, "se", 3, 3, 1, A);
    expect(fits(big, A)).toBe(true);
    expect(ratioOf(big)).toBeCloseTo(1, 4);
  });

  it("moves the crop, sliding along an edge it reaches", () => {
    const c = { x: 0.2, y: 0.2, w: 0.5, h: 0.5, angle: 0 };
    const m = dragHandle(c, "move", 10, 0.1, null, A);
    expect(m.x + m.w).toBeCloseTo(1, 5);
    expect(m.y).toBeCloseTo(0.3);
    expect(m.w).toBeCloseTo(0.5);
  });

  it("drags a turned crop along its own axes and keeps it inside", () => {
    const c = setAngle({ x: 0.25, y: 0.25, w: 0.5, h: 0.5, angle: 0 }, 20, A);
    const r = (20 * Math.PI) / 180;
    // a drag along the crop's width axis (cos, -sin) widens it without changing its height
    const e = dragHandle(c, "e", 0.05 * Math.cos(r), -0.05 * Math.sin(r), null, A);
    expect(e.w * A).toBeCloseTo(c.w * A + 0.05, 5);
    expect(e.h).toBeCloseTo(c.h, 5);
    expect(fits(dragHandle(c, "sw", -3, 3, null, A), A)).toBe(true);
    expect(fits(fitToImage({ x: -0.2, y: 0.5, w: 1.2, h: 0.9, angle: 12 }, A), A)).toBe(true);
  });
});
