import { useCallback, useMemo, useRef, useState } from "react";
import { fetchPhoto, fetchView, type ViewData, type ViewSpec } from "../api/client";
import { memberCandidates, unfold, type Band, type Unfolded } from "./stacks";

const NO_BANDS: Band[] = [];

/** The view with unfolded stacks spliced in after their tops. The core has no "photos of stack n"
 * query, so members are same-size neighbours in the uncollapsed filter, checked one by one. */
export function useStacks(base: ViewData | null, spec: ViewSpec) {
  const [groups, setGroups] = useState<Unfolded[]>([]);
  const full = useRef<{ key: string; view: Promise<ViewData> } | null>(null);
  const shown = useMemo(() => (base ? unfold(base, groups) : null), [base, groups]);
  const groupsNow = useRef(groups);
  groupsNow.current = groups;
  /** What `view` will be once `v` is the base, for mapping focus before it renders. */
  const preview = (v: ViewData) => unfold(v, groupsNow.current).view;

  const fullView = (s: ViewSpec) => {
    const filter = { ...s.filter, collapse_stacks: false };
    const key = JSON.stringify(filter) + s.desc;
    if (full.current?.key !== key) {
      const view = fetchView({ filter, sort: "time", desc: s.desc, extras: ["aspect", "stack"] });
      view.catch(() => (full.current = null));
      full.current = { key, view };
    }
    return full.current.view;
  };

  /** Finds a stack's members (all but the top); `missed` counts members it could not place. */
  const members = async (s: ViewSpec, topId: number, count: number): Promise<{ g: Unfolded; missed: number }> => {
    const v = await fullView(s);
    const cands = memberCandidates(v, topId, count);
    const stackOf = (await fetchPhoto(topId)).stack?.id;
    const found: number[] = [];
    for (let i = 0; i < cands.length && found.length < count - 1 && stackOf !== undefined; i += 8) {
      const batch = cands.slice(i, i + 8);
      const infos = await Promise.all(batch.map((j) => fetchPhoto(v.ids[j]).catch(() => null)));
      infos.forEach((p, k) => p?.stack?.id === stackOf && found.push(batch[k]));
    }
    found.sort((a, b) => a - b);
    const g = { top: topId, ids: found.map((j) => v.ids[j]), info: found.map((j) => v.info[j]), aspect: found.map((j) => v.aspect?.[j] ?? 1500) };
    return { g, missed: count - 1 - found.length };
  };

  /** Unfolds the stack topped by `topId`, or folds it when it is open; resolves to a notice. */
  const toggle = useCallback(
    async (topId: number, count: number): Promise<string> => {
      if (groups.some((g) => g.top === topId)) {
        setGroups((gs) => gs.filter((g) => g.top !== topId));
        return "";
      }
      const { g, missed } = await members(spec, topId, count);
      setGroups((gs) => [...gs.filter((x) => x.top !== topId), g]);
      return missed > 0 ? `${missed} of ${count} photos in this stack are outside the filter or too far away in time to show` : "";
    },
    [groups, spec],
  );

  /** Folds every stack and drops the cached uncollapsed view (after a stack change). */
  const reset = useCallback(() => {
    full.current = null;
    setGroups([]);
  }, []);

  /** Keeps unfolded members' marks in step with the view, so a refetch shows them right. */
  const patch = useCallback(
    (id: number, info: number) => {
      for (const g of groups) {
        const j = g.ids.indexOf(id);
        if (j >= 0) g.info[j] = info;
      }
    },
    [groups],
  );

  /** Drops the cached uncollapsed view only (the catalog changed). */
  const invalidate = useCallback(() => void (full.current = null), []);

  return { view: shown?.view ?? null, bands: shown?.bands ?? NO_BANDS, groups, toggle, reset, invalidate, patch, preview };
}
