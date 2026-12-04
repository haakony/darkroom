import { useEffect, useRef, useState } from "react";
import { fetchPhoto } from "../api/client";
import { Modal } from "../org/Dialogs";
import { onDevEvent, startExport, type ExportReq } from "./api";
import { dateOf, EXT, extOf, fileStem, insertToken, isAbsolute, NAME_PRESETS, stemOf, TOKENS, type Format } from "./exportName";
import "./develop.css";

type Prefs = Omit<ExportReq, "ids" | "long_edge" | "quality"> & { quality: number; long_edge: string };
export type ExportKind = ExportReq["format"];
const KEY = "nr.export";
const DEFAULTS: Prefs = { format: "jpeg", quality: 90, long_edge: "", folder: "", name: "{name}", metadata: "all" };
function loadPrefs(): Prefs {
  try {
    return { ...DEFAULTS, ...JSON.parse(localStorage.getItem(KEY) ?? "{}") };
  } catch {
    return DEFAULTS;
  }
}

interface Progress {
  done: number;
  total: number;
  failed: number;
}

/** Export: settings, then progress from the core's export events, then the result. */
export function ExportDialog({ ids, format, onClose }: { ids: number[]; format?: ExportKind; onClose: () => void }) {
  const [f, setF] = useState(() => ({ ...loadPrefs(), ...(format && { format }) }));
  const [sample, setSample] = useState<{ name: string; date: string; ext: string } | null>(null);
  const [job, setJob] = useState<number | null>(null);
  const [prog, setProg] = useState<Progress | null>(null);
  const [error, setError] = useState("");
  const nameRef = useRef<HTMLInputElement>(null);
  const seen = useRef(new Map<number, Progress>());
  const jobRef = useRef<number | null>(null);
  const set = (patch: Partial<Prefs>) => setF((old) => ({ ...old, ...patch }));

  useEffect(() => {
    if (!ids.length) return;
    fetchPhoto(ids[0]).then((p) => setSample({ name: stemOf(p.file_name), date: dateOf(p.capture_time ?? Date.now() / 1000), ext: extOf(p.file_name) }), () => {});
  }, [ids]);
  // Listen before starting, so no early event is missed; keep each job's latest progress.
  useEffect(
    () =>
      onDevEvent((e) => {
        if (e.type !== "export" || !("job" in e) || !("failed" in e)) return;
        seen.current.set(e.job, { done: e.done, total: e.total, failed: e.failed });
        setProg((p) => (jobRef.current === e.job ? seen.current.get(e.job)! : p));
      }),
    [],
  );

  const go = async () => {
    setError("");
    if (!isAbsolute(f.folder)) return setError("Choose a folder, or type an absolute path.");
    try {
      localStorage.setItem(KEY, JSON.stringify(f));
    } catch {
      /* preferences are optional */
    }
    const edge = parseInt(f.long_edge, 10);
    try {
      const r = await startExport({
        ids,
        format: f.format,
        quality: f.quality,
        long_edge: edge > 0 ? edge : undefined,
        folder: f.folder.trim(),
        name: f.name || "{name}",
        metadata: f.metadata,
      });
      jobRef.current = r.job;
      setJob(r.job);
      setProg(seen.current.get(r.job) ?? { done: 0, total: ids.length, failed: 0 });
    } catch (e) {
      setError(String((e as Error).message ?? e).replace(/^\d+ /, ""));
    }
  };
  const pick = async () => {
    const [p] = (await window.nr?.pickFolders()) ?? [];
    if (p) set({ folder: p });
  };
  const token = (t: string) => {
    const el = nameRef.current;
    const [name, at] = insertToken(f.name, t, el ? el.selectionStart : null);
    set({ name });
    requestAnimationFrame(() => el && (el.focus(), el.setSelectionRange(at, at)));
  };
  const original = f.format === "original";
  const ext = original ? (sample?.ext ?? "") : EXT[f.format as Format];
  const preview = sample ? `${fileStem(f.name, sample.name, 1, ids.length, sample.date)}${ext && `.${ext}`}` : "…";
  const finished = prog && prog.done >= prog.total && job !== null;
  const n = ids.length;

  if (job !== null && prog) {
    const pct = prog.total ? (100 * prog.done) / prog.total : 100;
    return (
      <Modal title={finished ? "Export finished" : `Exporting ${n.toLocaleString("en")} photo${n === 1 ? "" : "s"}…`} onClose={onClose}>
        <div className="ex-bar">
          <div style={{ width: `${pct}%` }} />
        </div>
        <div className="modal-body">
          {prog.done.toLocaleString("en")} of {prog.total.toLocaleString("en")} done
          {prog.failed > 0 && <span className="ex-error"> · {prog.failed} failed (see the core log)</span>}
          <div className="ex-preview">{f.folder}</div>
        </div>
        <div className="modal-actions">
          {finished && window.nr && <button onClick={() => window.nr!.reveal(f.folder.trim())}>Show in folder</button>}
          <button className={finished ? "primary" : ""} onClick={onClose}>
            {finished ? "Done" : "Hide (export continues)"}
          </button>
        </div>
      </Modal>
    );
  }
  return (
    <Modal title={`Export ${n.toLocaleString("en")} photo${n === 1 ? "" : "s"}`} onClose={onClose} wide>
      <div className="ex-grid">
        <label>Format</label>
        <div className="modal-row">
          <select value={f.format} onChange={(e) => set({ format: e.currentTarget.value as Format })}>
            <option value="jpeg">JPEG</option>
            <option value="tiff">TIFF (16-bit)</option>
            <option value="png">PNG</option>
            <option value="original">Original files (unchanged)</option>
          </select>
          {f.format === "jpeg" && (
            <>
              <span>Quality</span>
              <input type="range" min={10} max={100} value={f.quality} onChange={(e) => set({ quality: Number(e.currentTarget.value) })} />
              <span>{f.quality}</span>
            </>
          )}
        </div>
        {!original && <label>Long edge</label>}
        {!original && <div className="modal-row">
          <input value={f.long_edge} placeholder="Full size" inputMode="numeric" onChange={(e) => set({ long_edge: e.currentTarget.value.replace(/\D/g, "") })} style={{ width: 110 }} />
          <span>px</span>
          {[2048, 3840].map((v) => (
            <button key={v} onClick={() => set({ long_edge: String(v) })}>
              {v}
            </button>
          ))}
          <button onClick={() => set({ long_edge: "" })}>Full</button>
        </div>}
        <label>Folder</label>
        <div className="modal-row">
          <input value={f.folder} placeholder="/absolute/path/to/folder" onChange={(e) => set({ folder: e.currentTarget.value })} style={{ flex: 1 }} />
          {window.nr && <button onClick={pick}>Choose…</button>}
        </div>
        <label>File name</label>
        <div className="modal-row">
          <input ref={nameRef} value={f.name} onChange={(e) => set({ name: e.currentTarget.value })} style={{ flex: 1 }} />
          <select value="" onChange={(e) => e.currentTarget.value && set({ name: e.currentTarget.value })}>
            <option value="">Presets…</option>
            {NAME_PRESETS.map((p) => (
              <option key={p}>{p}</option>
            ))}
          </select>
        </div>
        <span />
        <div className="ex-tokens">
          {TOKENS.map((t) => (
            <button key={t} onClick={() => token(t)} title="Insert at the cursor">
              {t}
            </button>
          ))}
          <span className="ex-preview">→ {preview}{n > 1 ? ` (+${n - 1} more)` : ""}</span>
        </div>
        {!original && <label>Metadata</label>}
        {!original && (
          <select value={f.metadata} onChange={(e) => set({ metadata: e.currentTarget.value as Prefs["metadata"] })}>
            <option value="all">All (camera, date, location)</option>
            <option value="copyright">Copyright only</option>
            <option value="none">None</option>
          </select>
        )}
      </div>
      <div className="ex-preview">
        Never overwrites: a taken name gets -2, -3…{" "}
        {original ? "Copies each file as it is, edits not applied, with its .xmp sidecar (ratings, keywords)." : "Colour: sRGB with an embedded profile."}
      </div>
      {error && <div className="ex-error">{error}</div>}
      <div className="modal-actions">
        <button onClick={onClose}>Cancel</button>
        <button className="primary" onClick={go} disabled={!n}>
          Export
        </button>
      </div>
    </Modal>
  );
}
