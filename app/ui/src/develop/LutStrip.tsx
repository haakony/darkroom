import { useEffect, useRef, useState } from "react";
import { render, type Lut } from "./api";
import type { EditDoc, LutRef } from "./doc";

export const STRIP_EDGE = 160;
const SETTLE_MS = 450;

interface Props {
  id: number;
  doc: EditDoc;
  luts: Lut[];
  /** True while the main render is busy: previews wait so slider drags stay fast. */
  busy: () => boolean;
  onPick(lut: LutRef | null, label: string): void;
}

/** Live previews of every LUT on the current photo and settings, rendered one at a time. */
export function LutStrip({ id, doc, luts, busy, onPick }: Props) {
  const [urls, setUrls] = useState<Record<string, string>>({});
  const owned = useRef<Record<string, string>>({});
  const cur = doc.lut;
  const strength = cur?.strength || 1;
  const space = cur?.space ?? "srgb";
  // the previews depend on everything but which LUT is chosen
  const key = JSON.stringify({ ...doc, lut: null, s: strength, space, luts: luts.map((l) => l.id), id });

  useEffect(() => {
    let stop = false;
    const ctrl = new AbortController();
    const cells: [string, LutRef | null][] = [["none", null], ...luts.map((l): [string, LutRef] => [String(l.id), { id: l.id, strength, space }])];
    const wait = (ms: number) => new Promise((r) => setTimeout(r, ms));
    (async () => {
      await wait(SETTLE_MS);
      for (const [k, lut] of cells) {
        while (!stop && busy()) await wait(60);
        if (stop) return;
        try {
          const r = await render(id, { ...doc, lut }, STRIP_EDGE, false, ctrl.signal);
          if (stop) return URL.revokeObjectURL(r.url);
          const old = owned.current[k];
          owned.current[k] = r.url;
          setUrls((u) => ({ ...u, [k]: r.url }));
          if (old) setTimeout(() => URL.revokeObjectURL(old), 1000);
        } catch {
          if (stop) return;
        }
      }
    })();
    return () => {
      stop = true;
      ctrl.abort();
    };
  }, [key]);

  useEffect(() => {
    setUrls({});
    return () => {
      Object.values(owned.current).forEach((u) => URL.revokeObjectURL(u));
      owned.current = {};
    };
  }, [id]);

  const cell = (k: string, name: string, lut: LutRef | null) => (
    <button key={k} className={`dv-lut${(cur?.id ?? null) === (lut?.id ?? null) ? " on" : ""}`} onClick={() => onPick(lut, `LUT: ${name}`)} title={name}>
      <span className="dv-lut-img">{urls[k] ? <img src={urls[k]} alt="" draggable={false} /> : <span className="dv-lut-wait" />}</span>
      <span className="dv-lut-name">{name}</span>
    </button>
  );
  return (
    <div className="dv-lutstrip">
      {cell("none", "None", null)}
      {luts.map((l) => cell(String(l.id), l.name, { id: l.id, strength: cur?.id === l.id ? cur.strength : strength, space }))}
    </div>
  );
}
