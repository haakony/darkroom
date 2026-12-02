import { useEffect, useRef, useState } from "react";
import { fetchPhoto, type PhotoInfo } from "../api/client";
import { chipCounts, type Chip } from "./keywords";

/** Photos looked at for chips; a bigger selection shows counts over the first ones. */
export const SAMPLE = 500;
const PARALLEL = 16;

/** Fetches photo info for ids, a few at a time; stops early when `stale()` turns true. */
export async function infosOf(ids: number[], stale: () => boolean = () => false): Promise<PhotoInfo[]> {
  const out: PhotoInfo[] = new Array(ids.length);
  let next = 0;
  const worker = async () => {
    while (next < ids.length && !stale()) {
      const i = next++;
      out[i] = await fetchPhoto(ids[i]).catch(() => null as unknown as PhotoInfo);
    }
  };
  await Promise.all(Array.from({ length: Math.min(PARALLEL, ids.length) }, worker));
  return out.filter(Boolean);
}

/** Keyword chips for the target photos, refetched when the targets or `tick` change. */
export function useSelectionKeywords(ids: number[], tick: number, paths: Map<number, string>) {
  const [chips, setChips] = useState<Chip[]>([]);
  const [loading, setLoading] = useState(false);
  const seq = useRef(0);
  const key = ids.length > SAMPLE ? `${ids.length}:${ids.slice(0, 8).join(",")}` : ids.join(",");
  useEffect(() => {
    const n = ++seq.current;
    if (!ids.length) return setChips([]);
    setLoading(true);
    const t = setTimeout(async () => {
      const infos = await infosOf(ids.slice(0, SAMPLE), () => n !== seq.current);
      if (n !== seq.current) return;
      setChips(chipCounts(infos.map((p) => (p.keywords ?? []).map((k) => k.id)), paths));
      setLoading(false);
    }, 120);
    return () => clearTimeout(t);
  }, [key, tick, paths]);
  return { chips, loading, sampled: ids.length > SAMPLE };
}
