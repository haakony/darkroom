import { useCallback, useEffect, useRef, useState } from "react";
import { fetchFolders, fetchPhoto, fetchView, postMarks, type Folder, type PhotoInfo, type ViewData, type ViewSpec } from "./api/client";
import { FilterBar } from "./library/FilterBar";
import { FolderTree } from "./library/FolderTree";
import { Grid } from "./library/Grid";
import { step, type Layout } from "./library/layout";
import { applyChange, changeForKey } from "./library/marks";

export function App() {
  const [spec, setSpec] = useState<ViewSpec>({ filter: {}, sort: "time", desc: true });
  const [view, setView] = useState<ViewData | null>(null);
  const [version, setVersion] = useState(0);
  const [folders, setFolders] = useState<Folder[]>([]);
  const [cellSize, setCellSize] = useState(170);
  const [focus, setFocus] = useState(0);
  const [selection, setSelection] = useState<Set<number>>(new Set());
  const [info, setInfo] = useState<PhotoInfo | null>(null);
  const [error, setError] = useState("");
  const [took, setTook] = useState(0);
  const layout = useRef<Layout | null>(null);
  const onLayout = useCallback((l: Layout) => (layout.current = l), []);

  useEffect(() => {
    fetchFolders().then(setFolders, (e) => setError(String(e)));
  }, []);

  useEffect(() => {
    const ac = new AbortController();
    const t0 = performance.now();
    fetchView(spec, ac.signal).then(
      (v) => {
        setTook(performance.now() - t0);
        setView(v);
        setFocus(0);
        setSelection(new Set());
      },
      (e) => e.name !== "AbortError" && setError(String(e)),
    );
    return () => ac.abort();
  }, [spec]);

  useEffect(() => {
    if (!view?.count) return setInfo(null);
    const id = view.ids[focus];
    const t = setTimeout(() => fetchPhoto(id).then(setInfo, () => setInfo(null)), 120);
    return () => clearTimeout(t);
  }, [view, focus, version]);

  const targets = (): number[] => (selection.size ? [...selection] : view?.count ? [focus] : []);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (!view || e.target instanceof HTMLInputElement || e.target instanceof HTMLSelectElement) return;
      const l = layout.current;
      if (e.key.startsWith("Arrow") && l) {
        e.preventDefault();
        const next = step(l, view.count, focus, e.key);
        if (e.shiftKey) setSelection(new Set([...selection, focus, next]));
        else setSelection(new Set());
        setFocus(next);
        return;
      }
      if (e.key === "Home" || e.key === "End") {
        setFocus(e.key === "Home" ? 0 : view.count - 1);
        return;
      }
      if ((e.ctrlKey || e.metaKey) && e.key === "a") {
        e.preventDefault();
        setSelection(new Set(Array.from({ length: view.count }, (_, i) => i)));
        return;
      }
      if (e.ctrlKey || e.metaKey || e.altKey) return;
      const change = changeForKey(e.key, view.info[focus]);
      if (!change) return;
      const idx = targets();
      for (const i of idx) view.info[i] = applyChange(view.info[i], change);
      setVersion((v) => v + 1);
      postMarks(idx.map((i) => view.ids[i]), change).catch((err) => setError(String(err)));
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
    } else {
      setSelection(new Set());
    }
    setFocus(index);
  };

  const total = folders.reduce((a, f) => a + f.count, 0);
  return (
    <div className="app">
      <aside className="left">
        <FolderTree
          folders={folders}
          total={total}
          selected={spec.filter.folder}
          onSelect={(folder) => setSpec({ ...spec, filter: { ...spec.filter, folder } })}
        />
      </aside>
      <main className="center">
        <FilterBar spec={spec} onSpec={setSpec} cellSize={cellSize} onCellSize={setCellSize} />
        {view ? (
          <Grid
            view={view}
            version={version}
            cellSize={cellSize}
            focus={focus}
            selection={selection}
            onPointer={onPointer}
            onOpen={() => {}}
            onLayout={onLayout}
          />
        ) : (
          <div className="empty">{error || "Loading library…"}</div>
        )}
        <footer className="status">
          <span>{view ? `${view.count.toLocaleString()} photos` : ""}</span>
          {selection.size > 0 && <span>{selection.size.toLocaleString()} selected</span>}
          <span className="dim">view {took.toFixed(0)} ms</span>
          {error && <span className="err">{error}</span>}
        </footer>
      </main>
      <aside className="right">
        <div className="panel-title">Info</div>
        {info ? (
          <dl className="meta">
            <dt>File</dt>
            <dd>{info.file_name}</dd>
            <dt>Captured</dt>
            <dd>{info.capture_time ? new Date(info.capture_time * 1000).toISOString().replace("T", " ").slice(0, 19) : "—"}</dd>
            <dt>Camera</dt>
            <dd>{info.camera ?? "—"}</dd>
            <dt>Size</dt>
            <dd>{info.width && info.height ? `${info.width} × ${info.height}` : "—"}</dd>
            <dt>Format</dt>
            <dd>{info.format.toUpperCase()}</dd>
            <dt>Folder</dt>
            <dd className="path">{info.path}</dd>
          </dl>
        ) : (
          <div className="dim pad">No photo selected</div>
        )}
      </aside>
    </div>
  );
}
