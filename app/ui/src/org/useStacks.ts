import { useCallback, useMemo, useRef, useState } from "react";
import { fetchPhoto, fetchView, type ViewData, type ViewSpec } from "../api/client";
import { unfold, type Band, type Unfolded } from "./stacks";

const NO_BANDS: Band[] = [];

/** The view with unfolded stacks spliced in after their tops. Members come from the core's
 * `Filter.stack` (top first), narrowed by the rest of the library filter. */
export function useStacks(base: ViewData | null, spec: ViewSpec) {
  const [groups, setGroups] = useState<Unfolded[]>([]);
  const shown = useMemo(() => (base ? unfold(base, groups) : null), [base, groups]);
  const groupsNow = useRef(groups);
  groupsNow.current = groups;
  /** What `view` will be once `v` is the base, for mapping focus before it renders. */
  const preview = (v: ViewData) => unfold(v, groupsNow.current).view;

  /** A stack's members other than the top; `missed` counts those the filter leaves out. */
  const members = async (s: ViewSpec, topId: number, count: number): Promise<{ g: Unfolded; missed: number }> => {
    const stack = (await fetchPhoto(topId)).stack?.id;
    const empty = { g: { top: topId, ids: [], info: [], aspect: [] }, missed: count - 1 };
    if (stack === undefined) return empty;
    const filter = { ...s.filter, collapse_stacks: false, stack };
    const v = await fetchView({ filter, sort: s.sort, desc: s.desc, extras: ["aspect"] });
    const idx = Array.from({ length: v.count }, (_, i) => i).filter((i) => v.ids[i] !== topId);
    const g = { top: topId, ids: idx.map((i) => v.ids[i]), info: idx.map((i) => v.info[i]), aspect: idx.map((i) => v.aspect?.[i] ?? 1500) };
    return { g, missed: Math.max(0, count - 1 - g.ids.length) };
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
      return missed > 0 ? `${missed} of ${count} photos in this stack are outside the filter` : "";
    },
    [groups, spec],
  );

  /** Folds every stack (after a stack change). */
  const reset = useCallback(() => setGroups([]), []);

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

  /** Nothing is cached any more; kept so callers need no change. */
  const invalidate = useCallback(() => {}, []);

  return { view: shown?.view ?? null, bands: shown?.bands ?? NO_BANDS, groups, toggle, reset, invalidate, patch, preview };
}
