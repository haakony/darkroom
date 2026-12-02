import { useCallback, useEffect, useRef, useState } from "react";
import { fetchFolders, fetchPhoto, fetchRoots, fetchView, postHistory, postMarks } from "./api/client";
import type { Extra, Folder, MarkChange, PhotoInfo, Root, ViewData, ViewSpec } from "./api/client";
import { Compare, Cull, Loupe, Survey } from "./loupe";
import { FilterBar } from "./library/FilterBar";
import { FolderTree } from "./library/FolderTree";
import { stepIn, type AnyLayout, type LayoutKind } from "./library/geometry";
import { Grid } from "./library/Grid";
import { indexOfId, patchMarks } from "./library/lookup";
import { applyChange, changeForKey } from "./library/marks";
import { usePref } from "./library/prefs";
import { RightPanel } from "./library/RightPanel";
import { jobText, useCoreEvents } from "./library/useCoreEvents";

export type Mode = "grid" | "loupe" | "compare" | "survey" | "cull";
const EXTRAS: Extra[] = ["aspect", "burst"];
const VIEWERS = { loupe: Loupe, compare: Compare, survey: Survey, cull: Cull };
const MODE_KEYS: Record<string, Mode> = { g: "grid", e: "loupe", c: "compare", n: "survey", b: "cull" };

export function App() {
  const [spec, setSpec] = useState<ViewSpec>({ filter: {}, sort: "time", desc: true });
  const [view, setView] = useState<ViewData | null>(null);
  const [preserve, setPreserve] = useState(false);
  const [version, setVersion] = useState(0);
  const [folders, setFolders] = useState<Folder[]>([]);
  const [roots, setRoots] = useState<Root[]>([]);
  const [cellSize, setCellSize] = usePref("cellSize", 170);
  const [kind, setKind] = usePref<LayoutKind>("layout", "uniform");
  const [panels, setPanels] = useState(true);
  const [mode, setMode] = useState<Mode>("grid");
  const [focus, setFocus] = useState(0);
  const [selection, setSelection] = useState<Set<number>>(new Set());
  const [info, setInfo] = useState<PhotoInfo | null>(null);
  const [error, setError] = useState("");
  const [notice, setNotice] = useState("");
  const [took, setTook] = useState(0);
  const layout = useRef<AnyLayout | null>(null);
  const onLayout = useCallback((l: AnyLayout) => (layout.current = l), []);
  const latest = useRef({ view, focus, selection, spec });
  latest.current = { view, focus, selection, spec };
  const seq = useRef(0);

  useEffect(() => {
    if (!notice) return;
    const t = setTimeout(() => setNotice(""), 3000);
    return () => clearTimeout(t);
  }, [notice]);

  /** Fetches the view; `keep` maps focus and selection onto the new view by photo id. */
  const load = useCallback((s: ViewSpec, keep: boolean) => {
    const n = ++seq.current;
    const t0 = performance.now();
    fetchView({ ...s, extras: EXTRAS }).then(
      (v) => {
        if (n !== seq.current) return;
        setTook(performance.now() - t0);
        const { view: old, focus: f, selection: sel } = latest.current;
        if (keep && old?.count) {
          const k = indexOfId(v, old.ids[f]);
          const next = new Set<number>();
          for (const i of sel) {
            const j = indexOfId(v, old.ids[i]);
            if (j >= 0) next.add(j);
          }
          setFocus(k >= 0 ? k : Math.min(f, Math.max(0, v.count - 1)));
          setSelection(next);
        } else {
          setFocus(0);
          setSelection(new Set());
        }
        setPreserve(keep);
        setView(v);
      },
      (e) => n === seq.current && setError(String(e)),
    );
  }, []);

  const loadPlaces = useCallback(() => {
    fetchFolders().then(setFolders, (e) => setError(String(e)));
    fetchRoots().then(setRoots, () => setRoots([]));
  }, []);
  useEffect(loadPlaces, [loadPlaces]);
  useEffect(() => load(spec, false), [spec, load]);

  const { jobs, thumbVer } = useCoreEvents(() => {
    load(latest.current.spec, true);
    loadPlaces();
  });

  useEffect(() => {
    if (!view?.count) return setInfo(null);
    const id = view.ids[Math.min(focus, view.count - 1)];
    const t = setTimeout(() => fetchPhoto(id).then(setInfo, () => setInfo(null)), 120);
    return () => clearTimeout(t);
  }, [view, focus, version]);

  const mark = (idx: number[], change: MarkChange) => {
    const v = latest.current.view;
    if (!v || !idx.length) return;
    for (const i of idx) v.info[i] = applyChange(v.info[i], change);
    setVersion((x) => x + 1);
    postMarks(idx.map((i) => v.ids[i]), change).then(
      (changed) => {
        const cur = latest.current.view;
        if (cur && patchMarks(cur, changed)) setVersion((x) => x + 1);
      },
      (err) => setError(String(err)),
    );
  };

  const history = (which: "undo" | "redo") =>
    postHistory(which).then(
      (changed) => {
        if (!changed) return setNotice(`Nothing to ${which}`);
        const cur = latest.current.view;
        if (cur) patchMarks(cur, changed);
        setVersion((x) => x + 1);
        const n = changed.length;
        setNotice(`${which === "undo" ? "Undid" : "Redid"} marks on ${n.toLocaleString()} photo${n === 1 ? "" : "s"}`);
      },
      (err) => setError(String(err)),
    );

  const targets = (): number[] => (selection.size ? [...selection] : view?.count ? [focus] : []);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const t = e.target;
      if (t instanceof HTMLInputElement || t instanceof HTMLSelectElement || t instanceof HTMLTextAreaElement) return;
      const key = e.key.toLowerCase();
      const mod = e.ctrlKey || e.metaKey;
      if (mod && !e.altKey && (key === "z" || (e.ctrlKey && key === "y"))) {
        e.preventDefault();
        history(key === "y" || e.shiftKey ? "redo" : "undo");
        return;
      }
      if (mod && key === "f") {
        e.preventDefault();
        document.getElementById("search")?.focus();
        return;
      }
      if (e.key === "Tab" && !mod && !e.altKey) {
        e.preventDefault();
        setPanels((p) => !p);
        return;
      }
      if (!mod && !e.altKey && MODE_KEYS[key]) {
        if (view?.count) setMode(MODE_KEYS[key]);
        return;
      }
      if (mode !== "grid" || !view) return;
      const l = layout.current;
      if (e.key.startsWith("Arrow") && l) {
        e.preventDefault();
        const next = stepIn(l, view.count, focus, e.key);
        if (e.shiftKey) setSelection(new Set([...selection, focus, next]));
        else setSelection(new Set());
        setFocus(next);
        return;
      }
      if (e.key === "Home" || e.key === "End") {
        setFocus(e.key === "Home" ? 0 : view.count - 1);
        return;
      }
      if (mod && key === "a") {
        e.preventDefault();
        setSelection(new Set(Array.from({ length: view.count }, (_, i) => i)));
        return;
      }
      if (mod || e.altKey) return;
      if (key === "j") return setKind((k) => (k === "uniform" ? "justified" : "uniform"));
      const change = changeForKey(e.key, view.info[focus]);
      if (change) mark(targets(), change);
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  });

  const onPointer = (index: number, e: React.MouseEvent) => {
    if (e.shiftKey) {
      const [a, b] = [Math.min(focus, index), Math.max(focus, index)];
      const next = new Set(selection);
      for (let i = a; i <= b; i++) next.add(i);
      setSelection(next);
    } else if (e.ctrlKey || e.metaKey) {
      const next = new Set(selection);
      if (next.has(index)) next.delete(index);
      else next.add(index);
      setSelection(next);
    } else if (!selection.has(index) || e.detail < 2) {
      setSelection(new Set());
    }
    setFocus(index);
  };

  const Viewer = mode === "grid" ? null : VIEWERS[mode];
  const total = folders.reduce((a, f) => a + f.count, 0);
  const rootName = (id: number) => roots.find((r) => r.id === id)?.path.split(/[\\/]/).filter(Boolean).pop() ?? `folder ${id}`;

  return (
    <div className={`app${panels ? "" : " bare"}`}>
      {panels && (
        <aside className="left">
          <FolderTree
            folders={folders}
            roots={roots}
            total={total}
            selected={spec.filter.folder}
            onSelect={(folder) => setSpec({ ...spec, filter: { ...spec.filter, folder } })}
            onAdded={loadPlaces}
          />
        </aside>
      )}
      <main className="center">
        <FilterBar
          spec={spec}
          onSpec={setSpec}
          onText={(text) => setSpec((s) => ({ ...s, filter: { ...s.filter, text } }))}
          cellSize={cellSize}
          onCellSize={setCellSize}
          kind={kind}
          onKind={setKind}
        />
        {!view ? (
          <div className="empty">{error || "Loading library…"}</div>
        ) : Viewer ? (
          <div className="viewer">
            <Viewer
              view={view}
              version={version}
              focus={focus}
              selection={selection}
              onFocus={setFocus}
              onSelection={setSelection}
              onMark={mark}
              onExit={() => setMode("grid")}
            />
          </div>
        ) : (
          <Grid
            view={view}
            preserve={preserve}
            version={version}
            kind={kind}
            cellSize={cellSize}
            focus={focus}
            selection={selection}
            thumbVer={thumbVer}
            onPointer={onPointer}
            onOpen={(i) => {
              setFocus(i);
              setMode("loupe");
            }}
            onLayout={onLayout}
          />
        )}
        <footer className="status">
          <span>{view ? `${view.count.toLocaleString()} photos` : ""}</span>
          {selection.size > 0 && <span>{selection.size.toLocaleString()} selected</span>}
          {jobs.map((j) => (
            <span key={j.root} className="job">
              {jobText(j, rootName(j.root))}
            </span>
          ))}
          {notice && <span className="notice">{notice}</span>}
          <span className="spacer" />
          <span className="dim">view {took.toFixed(0)} ms</span>
          {error && <span className="err">{error}</span>}
        </footer>
      </main>
      {panels && (
        <aside className="right">
          <RightPanel
            marks={view?.count ? view.info[Math.min(focus, view.count - 1)] : null}
            count={selection.size || 1}
            info={info}
            onMark={(change) => mark(targets(), change)}
          />
        </aside>
      )}
    </div>
  );
}
