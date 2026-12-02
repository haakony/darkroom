import { describe, expect, it } from "vitest";
import { dateOf, fileStem, insertToken, isAbsolute, stemOf } from "./exportName";
import { BINS, clipping, decodeHistogram, histogramMax, histogramPath } from "./histogram";
import { LatestQueue } from "./queue";

describe("histogram header", () => {
  const encode = (chs: number[][]) => {
    let s = "";
    for (const c of chs) for (const v of c) s += String.fromCharCode(v & 255, v >> 8);
    return btoa(s);
  };
  it("decodes three channels of 64 u16 LE bins", () => {
    const r = Array.from({ length: BINS }, (_, i) => i * 1000);
    const g = Array.from({ length: BINS }, () => 65535);
    const b = Array.from({ length: BINS }, (_, i) => i);
    expect(decodeHistogram(encode([r, g, b]))).toEqual([r, g, b]);
  });
  it("rejects missing or short headers", () => {
    expect(decodeHistogram(null)).toBeNull();
    expect(decodeHistogram(btoa("abc"))).toBeNull();
    expect(decodeHistogram("%%%")).toBeNull();
  });
  it("scales to the inner bins and flags clipping", () => {
    const c = Array.from({ length: BINS }, () => 10);
    c[BINS - 1] = 1000;
    c[0] = 0;
    expect(histogramMax([c])).toBe(10);
    expect(clipping([c], 10)).toEqual({ shadows: false, highlights: true });
    expect(histogramPath([0, 4], 4, 10, 10)).toBe("M0,10L0.0,10.0L10.0,0.0L10,10Z");
  });
});

describe("render queue", () => {
  const deferred = () => {
    const calls: { req: number; resolve: (v: string) => void; reject: (e: unknown) => void }[] = [];
    const run = (req: number) => new Promise<string>((resolve, reject) => calls.push({ req, resolve, reject }));
    return { calls, run };
  };
  const tick = () => new Promise((r) => setTimeout(r, 0));

  it("keeps one request in flight per slot and runs only the newest waiting one", async () => {
    const { calls, run } = deferred();
    const got: number[] = [];
    const q = new LatestQueue<number, string>(run, (req) => got.push(req));
    q.push("a", 1);
    q.push("a", 2);
    q.push("a", 3);
    expect(calls.map((c) => c.req)).toEqual([1]);
    calls[0].resolve("one");
    await tick();
    expect(got).toEqual([1]);
    expect(calls.map((c) => c.req)).toEqual([1, 3]);
    calls[1].resolve("three");
    await tick();
    expect(got).toEqual([1, 3]);
    expect(q.busy()).toBe(false);
  });

  it("runs slots independently and ignores a cancelled slot's result", async () => {
    const { calls, run } = deferred();
    const got: string[] = [];
    const q = new LatestQueue<number, string>(run, (_r, res, slot) => got.push(`${slot}:${res}`));
    q.push("a", 1);
    q.push("b", 2);
    expect(calls).toHaveLength(2);
    q.cancel("a");
    calls[0].resolve("x");
    calls[1].resolve("y");
    await tick();
    expect(got).toEqual(["b:y"]);
    q.push("a", 4);
    calls[2].resolve("z");
    await tick();
    expect(got).toEqual(["b:y", "a:z"]);
  });

  it("reports failures and keeps going", async () => {
    const { calls, run } = deferred();
    const failed: number[] = [];
    const q = new LatestQueue<number, string>(run, () => {}, (req) => failed.push(req));
    q.push("a", 1);
    q.push("a", 2);
    calls[0].reject(new Error("boom"));
    await tick();
    expect(failed).toEqual([1]);
    expect(calls).toHaveLength(2);
  });
});

describe("export names", () => {
  it("fills tokens like the core, padding the sequence to at least 3 digits", () => {
    expect(fileStem("{name}_{seq}", "IMG_1", 7, 12, "2026-01-02")).toBe("IMG_1_007");
    expect(fileStem("{date}_{seq}", "x", 12, 1500, "2026-01-02")).toBe("2026-01-02_0012");
    expect(fileStem("{name}", "a", 1, 1, "")).toBe("a");
  });
  it("replaces unsafe characters and never returns an empty stem", () => {
    expect(fileStem("a/b:c?", "n", 1, 1, "")).toBe("a_b_c_");
    expect(fileStem(" ..hidden.. ", "n", 1, 1, "")).toBe("hidden");
    expect(fileStem("...", "n", 3, 2, "")).toBe("export_003");
  });
  it("helps the dialog build templates", () => {
    expect(dateOf(0)).toBe("1970-01-01");
    expect(stemOf("DSC0001.ARW")).toBe("DSC0001");
    expect(insertToken("ab", "{seq}", 1)).toEqual(["a{seq}b", 6]);
    expect(insertToken("ab", "{date}", null)).toEqual(["ab{date}", 8]);
    expect(isAbsolute("/tmp/x") && isAbsolute("C:\\x") && !isAbsolute("x/y")).toBe(true);
  });
});
