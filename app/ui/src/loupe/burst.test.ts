import { describe, expect, it } from "vitest";
import {
  burstAt,
  burstHeader,
  burstStarts,
  burstStep,
  cullPair,
  keepPickRejectRest,
  nextAfterMark,
  referenceFrame,
} from "./burst";

// Five bursts: [0], [1..4), [4..11), [11], [12..14)
const burst = Uint32Array.from([0, 1, 1, 1, 4, 4, 4, 4, 4, 4, 4, 11, 12, 12]);
const count = burst.length;
const starts = burstStarts(burst, count);

describe("burst grouping", () => {
  it("finds where each burst starts", () => {
    expect([...starts]).toEqual([0, 1, 4, 11, 12]);
  });

  it("treats every photo as its own burst without burst data", () => {
    expect([...burstStarts(undefined, 3)]).toEqual([0, 1, 2]);
  });

  it("locates the burst holding any index", () => {
    expect(burstAt(starts, count, 0)).toEqual({ k: 0, n: 5, start: 0, end: 1 });
    expect(burstAt(starts, count, 6)).toEqual({ k: 2, n: 5, start: 4, end: 11 });
    expect(burstAt(starts, count, 13)).toEqual({ k: 4, n: 5, start: 12, end: 14 });
  });

  it("writes the header as Burst k of n with frames and seconds", () => {
    const r = burstAt(starts, count, 6);
    expect(burstHeader(r, 12)).toBe("Burst 3 of 5 · 7 frames in 12 s");
    expect(burstHeader(r, null)).toBe("Burst 3 of 5 · 7 frames");
    expect(burstHeader(burstAt(starts, count, 11), 0)).toBe("Burst 4 of 5 · 1 frame in 0 s");
  });

  it("groups thousands into the header with separators", () => {
    expect(burstHeader({ k: 1233, n: 700000, start: 0, end: 2 }, null)).toBe("Burst 1,234 of 700,000 · 2 frames");
  });
});

describe("cull navigation", () => {
  it("auto-advances to the next frame, then into the next burst, and stops at the end", () => {
    expect(nextAfterMark(5, count)).toBe(6);
    expect(nextAfterMark(10, count)).toBe(11);
    expect(nextAfterMark(13, count)).toBe(13);
  });

  it("steps between bursts", () => {
    expect(burstStep(starts, count, 6, 1)).toBe(11);
    expect(burstStep(starts, count, 6, -1)).toBe(4);
    expect(burstStep(starts, count, 4, -1)).toBe(1);
    expect(burstStep(starts, count, 0, -1)).toBe(0);
    expect(burstStep(starts, count, 13, 1)).toBe(12);
  });

  it("uses the first picked frame as reference, else the first frame", () => {
    const r = burstAt(starts, count, 6);
    expect(referenceFrame(r, (i) => i === 7 || i === 9)).toBe(7);
    expect(referenceFrame(r, () => false)).toBe(4);
  });

  it("puts the reference beside the current frame", () => {
    const r = burstAt(starts, count, 6);
    expect(cullPair(r, 8, 6)).toEqual({ left: 6, right: 8, current: "right" });
    expect(cullPair(r, 6, 6)).toEqual({ left: 6, right: 7, current: "left" });
    expect(cullPair(r, 10, 10)).toEqual({ left: 10, right: null, current: "left" });
  });
});

describe("keep pick, reject rest", () => {
  it("picks the current frame and rejects every other frame of the burst", () => {
    const r = burstAt(starts, count, 2);
    expect(keepPickRejectRest(r, 2)).toEqual([
      { indices: [2], change: { flag: "pick" } },
      { indices: [1, 3], change: { flag: "reject" } },
    ]);
  });

  it("only picks a single-frame burst", () => {
    expect(keepPickRejectRest(burstAt(starts, count, 11), 11)).toEqual([{ indices: [11], change: { flag: "pick" } }]);
  });
});
