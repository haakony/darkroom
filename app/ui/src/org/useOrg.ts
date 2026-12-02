import { useCallback, useEffect, useMemo, useState } from "react";
import { fetchView, type Root } from "../api/client";
import { fetchAlbums, fetchKeywords, fetchSettings, putSettings, type Album, type Keyword, type Settings } from "../api/org";
import { keywordPaths } from "./keywords";

/** Missing photos: their ids (sorted) and, per root, how many are missing. */
export interface Missing {
  ids: Uint32Array;
  has(id: number): boolean;
  perRoot: Map<number, number>;
}

const NONE: Missing = { ids: new Uint32Array(0), has: () => false, perRoot: new Map() };

/** Membership by binary search over the sorted ids; no table to build, whatever the count. */
function missingOf(ids: Uint32Array, perRoot: Map<number, number>): Missing {
  const sorted = ids.slice().sort();
  const has = (id: number) => {
    let lo = 0;
    let hi = sorted.length - 1;
    while (lo <= hi) {
      const mid = (lo + hi) >> 1;
      if (sorted[mid] === id) return true;
      if (sorted[mid] < id) lo = mid + 1;
      else hi = mid - 1;
    }
    return false;
  };
  return { ids: sorted, has, perRoot };
}

/** Keywords, albums, missing files and catalog settings, each refetched on its own. */
export function useOrg(roots: Root[], rootFolder: (root: number) => number | undefined, onError: (e: unknown) => void) {
  const [keywords, setKeywords] = useState<Keyword[]>([]);
  const [albums, setAlbums] = useState<Album[]>([]);
  const [settings, setSettings] = useState<Settings>({ xmp_write: true });
  const [missing, setMissing] = useState<Missing>(NONE);
  const paths = useMemo(() => keywordPaths(keywords), [keywords]);

  const refreshKeywords = useCallback(() => fetchKeywords().then(setKeywords, onError), [onError]);
  const refreshAlbums = useCallback(() => fetchAlbums().then(setAlbums, onError), [onError]);
  const refreshMissing = useCallback(async () => {
    try {
      const all = await fetchView({ filter: { missing: true }, sort: "time", desc: true });
      const perRoot = new Map<number, number>();
      if (all.count) {
        for (const r of roots) {
          const f = rootFolder(r.id);
          if (f === undefined) continue;
          const v = await fetchView({ filter: { missing: true, folder: f }, sort: "time", desc: true });
          if (v.count) perRoot.set(r.id, v.count);
        }
      }
      setMissing(all.count ? missingOf(all.ids, perRoot) : NONE);
    } catch (e) {
      onError(e);
    }
  }, [roots, rootFolder, onError]);

  useEffect(() => {
    refreshKeywords();
    refreshAlbums();
    fetchSettings().then(setSettings, () => {});
  }, [refreshKeywords, refreshAlbums]);
  useEffect(() => {
    refreshMissing();
  }, [refreshMissing]);

  const saveSettings = useCallback(
    (patch: Partial<Settings>) => {
      setSettings((s) => ({ ...s, ...patch }));
      return putSettings(patch).then(setSettings, onError);
    },
    [onError],
  );

  return { keywords, paths, albums, settings, missing, refreshKeywords, refreshAlbums, refreshMissing, saveSettings };
}

export type Org = ReturnType<typeof useOrg>;
