import { describe, expect, it } from "vitest";
import { defaultDoc, getAt, isDefault, mergeDoc, normalize, presetFrom, renderDoc, resetAt, sameDoc, setAt, settingsToCopy } from "./doc";

describe("edit documents", () => {
  it("fills a null or partial document with defaults", () => {
    expect(normalize(null)).toEqual(defaultDoc());
    const d = normalize({ exposure: 1.5, wb: { temp: 20 } });
    expect(d.exposure).toBe(1.5);
    expect(d.wb).toEqual({ temp: 20, tint: 0 });
    expect(d.hsl.sat).toHaveLength(8);
    expect(isDefault(null) && isDefault({}) && !isDefault(d)).toBe(true);
  });

  it("merges key by key like the core: objects merge, arrays and values replace", () => {
    const base = normalize({ wb: { temp: 10, tint: 5 }, contrast: 30, crop: { x: 0.1, y: 0, w: 0.5, h: 0.5, angle: 2 } });
    const out = mergeDoc(base, { wb: { tint: -7 }, curve: [[0, 0.1], [1, 0.9]], lut: { id: 3, strength: 0.5 } });
    expect(out.wb).toEqual({ temp: 10, tint: -7 });
    expect(out.contrast).toBe(30);
    expect(out.curve).toEqual([[0, 0.1], [1, 0.9]]);
    expect(out.lut).toEqual({ id: 3, strength: 0.5 });
    expect(out.crop?.angle).toBe(2);
    expect(base.wb.tint).toBe(5);
    expect(mergeDoc(out, { lut: null }).lut).toBeNull();
  });

  it("reads and writes slider paths without touching other branches", () => {
    const d = defaultDoc();
    const e = setAt(d, "hsl.sat.3", 40);
    expect(getAt(e, "hsl.sat.3")).toBe(40);
    expect(e.hsl.hue).toBe(d.hsl.hue);
    expect(d.hsl.sat[3]).toBe(0);
    expect(setAt(d, "wb.temp", -12).wb).toEqual({ temp: -12, tint: 0 });
    expect(getAt(setAt(d, "sharpen.radius", 2), "sharpen.radius")).toBe(2);
  });

  it("resets one slider to its default", () => {
    const d = setAt(setAt(defaultDoc(), "sharpen.radius", 2.5), "exposure", 1);
    const r = resetAt(d, "sharpen.radius");
    expect(r.sharpen.radius).toBe(1);
    expect(r.exposure).toBe(1);
    expect(sameDoc(resetAt(r, "exposure"), null)).toBe(true);
  });

  it("copies everything but the crop, and presets keep only changed settings", () => {
    const d = normalize({ exposure: 0.7, crop: { x: 0, y: 0, w: 0.5, h: 0.5, angle: 0 }, nr: { luma: 20 } });
    const c = settingsToCopy(d);
    expect("crop" in c).toBe(false);
    expect(c.exposure).toBe(0.7);
    expect(presetFrom(d)).toEqual({ exposure: 0.7, nr: { luma: 20, color: 0 } });
    const pasted = mergeDoc(normalize({ crop: { x: 0.2, y: 0.2, w: 0.3, h: 0.3, angle: 1 } }), c);
    expect(pasted.crop?.x).toBe(0.2);
    expect(pasted.exposure).toBe(0.7);
  });

  it("leaves the crop out of renders while the crop tool is open", () => {
    const d = normalize({ crop: { x: 0.1, y: 0.1, w: 0.5, h: 0.5, angle: 3 }, exposure: 1 });
    expect(renderDoc(d, true).crop).toBeNull();
    expect(renderDoc(d, false)).toBe(d);
  });
});
