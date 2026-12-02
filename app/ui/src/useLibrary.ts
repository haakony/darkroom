import { useCallback, useEffect, useRef, useState } from "react";
import { fetchPhoto, fetchView, postMarks, type Changed, type Extra, type MarkChange, type PhotoInfo, type ViewData, type ViewSpec } from "./api/client";
import { indexOfId, patchMarks } from "./library/lookup";
import { applyChange } from "./library/marks";
import { useStacks } from "./org/useStacks";

const EXTRAS: Extra[] = ["aspect", "burst", "stack"];

/** Focus and selection of `old` carried onto `next` by photo id. */
export function remap(old: ViewData | null, next: ViewData, focus: number, sel: Set<number>) {
  if (!old?.count) return { focus: 0, selection: new Set<number>() };
  const k = indexOfId(next, old.ids[focus]);
  const selection = new Set<number>();
  for (const i of sel) {
    const j = indexOfId(next, old.ids[i]);
    if (j >= 0) selection.add(j);
  }
  return { focus: k >= 0 ? k : Math.min(focus, Math.max(0, next.count - 1)), selection };
}

/** The view, its focus and selection, and unfolded stacks. Stacks are collapsed in every mode
 * but cull, which needs each burst frame. */
export function useLibrary(collapse: boolean, onError: (e: unknown) => void) {
  const [spec, setSpec] = useState<ViewSpec>({ filter: {}, sort: "time", desc: true });
  const [base, setBase] = useState<ViewData | null>(null);
  const [preserve, setPreserve] = useState(false);
  const [version, setVersion] = useState(0);
  const [focus, setFocus] = useState(0);
  const [selection, setSelection] = useState<Set<number>>(new Set());
  const [info, setInfo] = useState<PhotoInfo | null>(null);
  const [took, setTook] = useState(0);
  const [infoTick, setInfoTick] = useState(0);
  const [collapsed, setCollapsed] = useState(collapse);
  const stacks = useStacks(base, spec);
  const view = stacks.view;
  const latest = useRef({ view, focus, selection, spec, collapse, preview: stacks.preview });
  latest.current = { view, focus, selection, spec, collapse, preview: stacks.preview };
  const seq = useRef(0);
  const remapNext = useRef(false);

  /** Fetches the view; `keep` maps focus and selection onto the new view by photo id. */
  const load = useCallback((s: ViewSpec, keep: boolean) => {
    const n = ++seq.current;
    const t0 = performance.now();
    const filter = { ...s.filter, collapse_stacks: latest.current.collapse || undefined };
    fetchView({ ...s, filter, extras: EXTRAS }).then(
      (v) => {
        if (n !== seq.current) return;
        setTook(performance.now() - t0);
        const { view: old, focus: f, selection: sel } = latest.current;
        // Mapped here, not in an effect, so a viewer may still move focus once the view lands.
        const r = keep ? remap(old, latest.current.preview(v), f, sel) : { focus: 0, selection: new Set<number>() };
        remapNext.current = false;
        setFocus(r.focus);
        setSelection(r.selection);
        setPreserve(keep);
        setCollapsed(!!filter.collapse_stacks);
        setBase(v);
      },
      (e) => n === seq.current && onError(e),
    );
  }, []);

  // After an unfold or fold, carry focus and selection over by photo id.
  const before = useRef<ViewData | null>(null);
  useEffect(() => {
    const old = before.current;
    before.current = view;
    if (!view || !remapNext.current || old === view) return;
    remapNext.current = false;
    const r = remap(old, view, latest.current.focus, latest.current.selection);
    setFocus(r.focus);
    setSelection(r.selection);
  }, [view]);

  useEffect(() => {
    stacks.reset();
    load(spec, false);
  }, [spec, load]);
  const first = useRef(true);
  useEffect(() => {
    if (first.current) return void (first.current = false);
    stacks.reset();
    load(latest.current.spec, true);
  }, [collapse]);

  const reload = useCallback(() => load(latest.current.spec, true), [load]);

  useEffect(() => {
    if (!view?.count) return setInfo(null);
    const id = view.ids[Math.min(focus, view.count - 1)];
    const t = setTimeout(() => fetchPhoto(id).then(setInfo, () => setInfo(null)), 120);
    return () => clearTimeout(t);
  }, [view, focus, version, infoTick]);

  const patchAll = (changed: Changed) => {
    const cur = latest.current.view;
    if (!cur) return 0;
    const n = patchMarks(cur, changed);
    for (const [id] of changed) {
      const i = indexOfId(cur, id);
      if (i >= 0) stacks.patch(id, cur.info[i]);
    }
    return n;
  };

  const mark = (idx: number[], change: MarkChange) => {
    const v = latest.current.view;
    if (!v || !idx.length) return;
    for (const i of idx) {
      v.info[i] = applyChange(v.info[i], change);
      stacks.patch(v.ids[i], v.info[i]);
    }
    setVersion((x) => x + 1);
    postMarks(idx.map((i) => v.ids[i]), change).then((changed) => patchAll(changed) && setVersion((x) => x + 1), onError);
  };

  /** Unfolds or folds the stack holding view index i; resolves to a notice ("" for none). */
  const toggleStack = async (i: number): Promise<string> => {
    if (!view) return "";
    const band = stacks.bands.find((b) => i >= b.start && i < b.end);
    const at = band ? band.start : i;
    const size = view.stack?.[at] ?? 0;
    if (size < 2) return "Not a stack";
    remapNext.current = true;
    setPreserve(true);
    try {
      return await stacks.toggle(view.ids[at], size);
    } catch (e) {
      remapNext.current = false;
      throw e;
    }
  };

  return {
    spec,
    setSpec,
    view,
    /** False while the view on screen still has the other stack folding (cull just opened). */
    ready: collapsed === collapse,
    bands: stacks.bands,
    preserve,
    version,
    bump: () => setVersion((x) => x + 1),
    focus,
    setFocus,
    selection,
    setSelection,
    info,
    refreshInfo: () => setInfoTick((t) => t + 1),
    took,
    reload,
    mark,
    patchAll,
    toggleStack,
    foldAll: stacks.reset,
    invalidateStacks: stacks.invalidate,
  };
}

export type Library = ReturnType<typeof useLibrary>;
