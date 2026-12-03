import { describe, expect, it } from "vitest";
import type { Crop } from "../develop/doc";
import { boxStyle, mapBox } from "./overlay";

/** Where shown point (u, v) in 0..1 samples the upright photo, as nr-image geom.rs renders it. */
function sample(c: Crop, a: number, u: number, v: number): [number, number] {
  const r = (c.angle * Math.PI) / 180;
  const du = (u - 0.5) * c.w * a;
  const dv = (v - 0.5) * c.h;
  const sx = Math.cos(r) * du + Math.sin(r) * dv;
  const sy = -Math.sin(r) * du + Math.cos(r) * dv;
  return [(c.x + c.w / 2) + sx / a, c.y + c.h / 2 + sy];
}

describe("face box overlay", () => {
  const face = { x: 0.4, y: 0.2, w: 0.1, h: 0.15 };

  it("keeps boxes as they are on an uncropped photo", () => {
    expect(mapBox(face, null, 1.5)).toEqual({ cx: 0.45, cy: 0.275, w: 0.1, h: 0.15, angle: 0 });
  });

  it("maps through a plain crop", () => {
    const c = { x: 0.25, y: 0.1, w: 0.5, h: 0.5, angle: 0 };
    const s = mapBox(face, c, 1.5)!;
    expect(s.cx).toBeCloseTo(0.4);
    expect(s.cy).toBeCloseTo(0.35);
    expect(s.w).toBeCloseTo(0.2);
    expect(s.h).toBeCloseTo(0.3);
  });

  it("inverts the renderer's crop and straighten for any angle", () => {
    const a = 1.5;
    for (const angle of [-30, -7.5, 12, 45]) {
      const c = { x: 0.2, y: 0.15, w: 0.55, h: 0.6, angle };
      const shown = (c.w * a) / c.h;
      for (const [u, v] of [[0.5, 0.5], [0.2, 0.7], [0.9, 0.1]]) {
        const [px, py] = sample(c, a, u, v);
        const s = mapBox({ x: px, y: py, w: 0, h: 0 }, c, shown)!;
        expect(s.cx).toBeCloseTo(u, 6);
        expect(s.cy).toBeCloseTo(v, 6);
        expect(s.angle).toBe(angle);
      }
    }
  });

  it("hides faces the crop cut away", () => {
    expect(mapBox({ x: 0.9, y: 0.9, w: 0.05, h: 0.05 }, { x: 0, y: 0, w: 0.5, h: 0.5, angle: 0 }, 1.5)).toBeNull();
  });

  it("places and turns the box in CSS", () => {
    expect(boxStyle({ cx: 0.5, cy: 0.75, w: 0.5, h: 0.5, angle: 10 })).toEqual({ left: "25%", top: "50%", width: "50%", height: "50%", transform: "rotate(10deg)" });
  });
});
