import { afterEach, describe, expect, it, vi } from "vitest";
import type { Cluster } from "../api/client";
import { boundsBox, clusterKey, coreZoom, countLabel, debounce, diffMarkers, extent, filterBox, Latest, markerSize } from "./clusters";
import { problemText, styleHost } from "./MapMessage";

const c = (lat: number, lon: number, count: number, sample = 1, bbox: Cluster["bbox"] = [lon, lat, lon, lat]): Cluster => ({ lat, lon, count, sample, bbox });

describe("cluster requests and placement", () => {
  it("asks the core one zoom level deeper, for its 256 px tiles", () => {
    expect(coreZoom(0)).toBe(1);
    expect(coreZoom(4.5)).toBe(5.5);
    expect(coreZoom(-0.5)).toBe(0.5);
  });

  it("sends the visible box, the whole world when the view wraps", () => {
    expect(boundsBox(5, 60, 8, 63)).toEqual([5, 60, 8, 63]);
    expect(boundsBox(170, -10, 200, 10)).toEqual([170, -10, 200, 10]);
    expect(boundsBox(-400, -95, 300, 95)).toEqual([-180, -90, 180, 90]);
    expect(boundsBox(-229.5, -1.6, 120.3, 5.2)).toEqual([-180, -1.6, 180, 5.2]);
  });

  it("widens a cluster's extent into a filter box", () => {
    filterBox([6, 62.4, 6, 62.4], 0.01).forEach((v, i) => expect(v).toBeCloseTo([5.99, 62.39, 6.01, 62.41][i], 9));
    expect(filterBox([0, -90, 1, 90])[1]).toBe(-90);
  });

  it("fits all clusters", () => {
    expect(extent([])).toBeNull();
    expect(extent([c(60, 5, 3, 1, [4, 59, 6, 61]), c(-33, 151, 1)])).toEqual([4, -33, 151, 61]);
  });

  it("sizes markers by count", () => {
    expect(markerSize(1)).toBe(40);
    expect(markerSize(10)).toBeGreaterThan(markerSize(2));
    expect(markerSize(10_000_000)).toBe(56);
    expect([countLabel(999), countLabel(1250), countLabel(80_412), countLabel(388_972)]).toEqual(["999", "1.3k", "80k", "389k"]);
  });

  it("keeps markers that did not change and swaps the rest", () => {
    const a = c(1, 2, 5, 9);
    const b = c(3, 4, 1, 7);
    const shown = [clusterKey(a), clusterKey(b)];
    const moved = c(3, 4, 2, 7);
    expect(diffMarkers(shown, [a, moved])).toEqual({ add: [moved], remove: [clusterKey(b)] });
    expect(diffMarkers([], [a, a])).toEqual({ add: [a], remove: [] });
  });
});

describe("debounce and stale requests", () => {
  afterEach(() => vi.useRealTimers());

  it("runs once with the last arguments after the pause", () => {
    vi.useFakeTimers();
    const seen: number[] = [];
    const d = debounce((n: number) => seen.push(n), 200);
    d(1);
    vi.advanceTimersByTime(150);
    d(2);
    vi.advanceTimersByTime(150);
    expect(seen).toEqual([]);
    vi.advanceTimersByTime(60);
    expect(seen).toEqual([2]);
    d(3);
    d.flush();
    expect(seen).toEqual([2, 3]);
    d(4);
    d.cancel();
    vi.advanceTimersByTime(500);
    expect(seen).toEqual([2, 3]);
  });

  it("aborts the older request and drops its answer", async () => {
    const l = new Latest();
    const signals: AbortSignal[] = [];
    let release!: (v: string) => void;
    const first = l.run((s) => (signals.push(s), new Promise<string>((r) => (release = r))));
    const second = l.run(async (s) => (signals.push(s), "new"));
    release("old");
    expect(await first).toBeUndefined();
    expect(await second).toBe("new");
    expect(signals.map((s) => s.aborted)).toEqual([true, false]);
    const failing = l.run(async () => {
      throw new Error("boom");
    });
    await expect(failing).rejects.toThrow("boom");
    const aborted = l.run((s) => new Promise((_, rej) => s.addEventListener("abort", () => rej(new Error("aborted")))));
    l.cancel();
    expect(await aborted).toBeUndefined();
  });
});

describe("map problems", () => {
  it("names the style host and the setting, without links", () => {
    expect(styleHost("https://tiles.openfreemap.org/styles/liberty")).toBe("tiles.openfreemap.org");
    expect(styleHost("not a url")).toBe("not a url");
    for (const p of ["webgl", "style", "tiles"] as const) {
      const t = problemText(p, "https://tiles.openfreemap.org/styles/liberty");
      expect(t.body).not.toMatch(/https?:/);
      if (p !== "webgl") expect(t.body).toContain("map_style");
    }
  });
});
