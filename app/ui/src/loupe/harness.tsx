import { useEffect, useRef, useState } from "react";
import { fetchView, postHistory, postMarks, type Changed, type MarkChange, type ViewData } from "../api/client";
import { applyChange } from "../library/marks";
import { burstAt, burstStarts } from "./burst";
import { Compare, Cull, Loupe, Survey, type ViewerProps } from "./index";

// Dev-only page at /#harness: a stand-in for App so the viewers can be tested and shot alone.
type Mode = "grid" | "loupe" | "compare" | "survey" | "cull";
const MODES: [Mode, string][] = [["grid", "G"], ["loupe", "E"], ["compare", "C"], ["survey", "N"], ["cull", "B"]];
const VIEWERS = { loupe: Loupe, compare: Compare, survey: Survey, cull: Cull };

declare global {
  interface Window {
    harness?: {
      setMode(m: Mode): void;
      setFocus(i: number): void;
      select(indices: number[]): void;
      findBurst(minFrames: number, from?: number): number;
      view(): ViewData | null;
    };
  }
}

/** Write core-reported [id, packed marks] pairs into the view's info. */
function applyChanged(view: ViewData, changed: Changed) {
  const byId = new Map(changed);
  for (let i = 0; i < view.count && byId.size; i++) {
    const m = byId.get(view.ids[i]);
    if (m === undefined) continue;
    view.info[i] = ((view.info[i] & 0xffffff) | (m << 24)) >>> 0;
    byId.delete(view.ids[i]);
  }
}

export function Harness() {
  const [view, setView] = useState<ViewData | null>(null);
  const [version, setVersion] = useState(0);
  const [mode, setMode] = useState<Mode>("loupe");
  const [focus, setFocus] = useState(0);
  const [selection, setSelection] = useState<Set<number>>(new Set());
  const [log, setLog] = useState("");
  const [error, setError] = useState("");
  const viewRef = useRef<ViewData | null>(null);
  viewRef.current = view;

  useEffect(() => {
    fetchView({ filter: {}, sort: "time", desc: true, extras: ["aspect", "burst"] }).then(setView, (e) => setError(String(e)));
  }, []);

  useEffect(() => {
    window.harness = {
      setMode,
      setFocus,
      select: (ix) => setSelection(new Set(ix)),
      view: () => viewRef.current,
      findBurst: (min, from = 0) => {
        const v = viewRef.current;
        if (!v) return -1;
        const starts = burstStarts(v.burst, v.count);
        for (let i = from; i < v.count; ) {
          const r = burstAt(starts, v.count, i);
          if (r.end - r.start >= min) return r.start;
          i = r.end;
        }
        return -1;
      },
    };
  }, []);

  const history = (which: "undo" | "redo") =>
    postHistory(which).then(({ kind, changed }) => {
      const ch = kind === "marks" ? (changed as Changed | null) : null;
      if (!ch || !viewRef.current) return setLog(`nothing to ${which}`);
      applyChanged(viewRef.current, ch);
      setVersion((x) => x + 1);
      setLog(`${which}: ${ch.length} photo(s)`);
    }, (e) => setError(String(e)));

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.target instanceof HTMLInputElement) return;
      const k = e.key.toLowerCase();
      if ((e.ctrlKey || e.metaKey) && k === "z") return e.preventDefault(), void history(e.shiftKey ? "redo" : "undo");
      if (e.ctrlKey && k === "y") return e.preventDefault(), void history("redo");
      if (e.ctrlKey || e.metaKey || e.altKey) return;
      const m = MODES.find(([, key]) => key.toLowerCase() === k);
      if (m) return e.preventDefault(), setMode(m[0]);
      if (mode === "grid" && view && e.key.startsWith("Arrow")) {
        setFocus((f) => Math.max(0, Math.min(view.count - 1, f + (e.key === "ArrowRight" || e.key === "ArrowDown" ? 1 : -1))));
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  });

  const onMark = (indices: number[], change: MarkChange) => {
    if (!view) return;
    for (const i of indices) view.info[i] = applyChange(view.info[i], change);
    setVersion((x) => x + 1);
    setLog(`marked ${indices.length} photo(s) ${JSON.stringify(change)}`);
    postMarks(indices.map((i) => view.ids[i]), change).catch((e) => setError(String(e)));
  };

  const props: ViewerProps | null = view && {
    view,
    version,
    focus,
    selection,
    onFocus: setFocus,
    onSelection: setSelection,
    onMark,
    onExit: () => setMode("grid"),
  };
  const Viewer = mode !== "grid" ? VIEWERS[mode] : null;
  return (
    <div className="lp-harness">
      <div className="lp-harness-top">
        <b>Viewer harness</b>
        {MODES.map(([m, k]) => (
          <button key={m} className={mode === m ? "on" : ""} onClick={() => setMode(m)}>
            {m} <span className="lp-dimtext">{k}</span>
          </button>
        ))}
        <label className="lp-dimtext">
          focus <input type="number" value={focus} min={0} style={{ width: 90 }} onChange={(e) => setFocus(Number(e.target.value) || 0)} />
        </label>
        <button onClick={() => setSelection(new Set(Array.from({ length: 6 }, (_, k) => focus + k).filter((i) => i < (view?.count ?? 0))))}>
          select 6 from focus
        </button>
        <button onClick={() => setSelection(new Set())}>clear selection ({selection.size})</button>
        <button onClick={() => { const i = window.harness!.findBurst(5, focus + 1); if (i >= 0) setFocus(i); }}>next burst ≥ 5</button>
        <span className="lp-dimtext">{view ? `${view.count.toLocaleString("en")} photos` : "loading…"} · {log}</span>
        {error && <span className="err">{error}</span>}
      </div>
      {props && Viewer ? (
        <Viewer key={mode} {...props} />
      ) : (
        <div className="lp-harness-grid">
          {view ? `Grid stand-in · focus ${focus.toLocaleString("en")} · press E, C, N or B` : error || "Loading view…"}
        </div>
      )}
    </div>
  );
}
