import { useEffect, useState } from "react";
import { addCatalog, listCatalogs, removeCatalog, startImport, type FolderChoices, type ImportSummary, type SavedCatalog } from "../api/client";
import { Modal } from "../org/Dialogs";
import { Folders } from "./Folders";
import { catalogName, catalogStatus, headline, phaseText, progress } from "./summary";
import { Summary } from "./SummaryView";
import { useJob } from "./useJob";

type Run = { path: string; dry: boolean; queue: string[] };

/** The Lightroom window: saved catalogs on the left, the selected one's folders on the right. */
export function LightroomDialog({ onClose }: { onClose: () => void }) {
  const [cats, setCats] = useState<SavedCatalog[]>([]);
  const [sel, setSel] = useState<string | null>(null);
  const [choices, setChoices] = useState<Record<string, FolderChoices>>({});
  const [previews, setPreviews] = useState<Record<string, { summary: ImportSummary; with: string }>>({});
  const [results, setResults] = useState<Record<string, ImportSummary>>({});
  const [keepMissing, setKeepMissing] = useState(false);
  const [job, setJob] = useState<number | null>(null);
  const [run, setRun] = useState<Run | null>(null);
  const [err, setErr] = useState("");

  const refresh = () =>
    listCatalogs().then((c) => {
      setCats(c);
      setSel((s) => (s && c.some((x) => x.path === s) ? s : (c[0]?.path ?? null)));
    }, fail);
  const fail = (e: unknown) => setErr(String((e as Error)?.message ?? e));
  useEffect(() => void refresh(), []);

  const chosen = (path: string) => choices[path] ?? {};
  const start = (r: Run) => {
    setErr("");
    setRun(r);
    setResults(({ [r.path]: _, ...rest }) => rest);
    startImport(r.path, r.dry, keepMissing, chosen(r.path)).then(setJob, (e) => (fail(e), setRun(null)));
  };
  const running = useJob(job, (j) => {
    setJob(null);
    const r = run;
    if (!r) return;
    if (j.state === "failed" || !j.summary) {
      setRun(null);
      return fail(j.error ?? "The import failed");
    }
    const summary = j.summary;
    if (r.dry) setPreviews((p) => ({ ...p, [r.path]: { summary, with: JSON.stringify(chosen(r.path)) } }));
    else setResults((p) => ({ ...p, [r.path]: summary }));
    const [next, ...queue] = r.queue;
    if (next) start({ path: next, dry: r.dry, queue });
    else setRun(null);
    if (!r.dry) void refresh();
  });
  const busy = run !== null;
  const all = (dry: boolean) => {
    const [first, ...queue] = cats.filter((c) => c.exists).map((c) => c.path);
    if (first) start({ path: first, dry, queue });
  };
  const choose = (path: string, lr: string, to: string | null | undefined) =>
    setChoices((c) => {
      const { [lr]: _, ...rest } = c[path] ?? {};
      return { ...c, [path]: to === undefined ? rest : { ...rest, [lr]: to } };
    });

  const cat = cats.find((c) => c.path === sel);
  const preview = sel ? previews[sel] : undefined;
  const result = sel ? results[sel] : undefined;
  const stale = !!(sel && preview && preview.with !== JSON.stringify(chosen(sel)));
  return (
    <Modal title="Lightroom catalogs" onClose={busy ? () => {} : onClose} huge>
      <div className="lr-split">
        <div className="lr-side">
          {cats.map((c) => {
            const name = catalogName(c);
            return (
              <div key={c.path} className={`lr-cat${c.path === sel ? " on" : ""}${c.exists ? "" : " gone"}`} onClick={() => !busy && setSel(c.path)} title={c.path}>
                <div className="lr-cat-title">
                  <b>{name.title}</b>
                  {!busy && (
                    <button className="lr-x" title="Forget this catalog (the file stays where it is)" onClick={(e) => (e.stopPropagation(), removeCatalog(c.path).then(setCats, fail))}>
                      ×
                    </button>
                  )}
                </div>
                <div className="dim">{name.sub}</div>
                <div className="dim">
                  {c.images.toLocaleString()} photos · {c.rated.toLocaleString()} rated
                </div>
                <div className={c.exists ? "dim" : "err"}>{catalogStatus(c)}</div>
              </div>
            );
          })}
          <AddCatalog disabled={busy} onAdded={(list, path) => (setCats(list), setSel(path))} onError={fail} />
        </div>
        <div className="lr-main">
          {!cat && <div className="dim">Add a Lightroom catalog (.lrcat) to see its folders. Catalog files are only read; marks are added to your photos and never removed.</div>}
          {cat && (
            <>
              <div className="lr-head">
                <b>
                  {catalogName(cat).title} · {catalogName(cat).sub}
                </b>
                <span className="dim mono" title={cat.path}>
                  {cat.path}
                </span>
              </div>
              {busy && running && (
                <div className="im-progress">
                  <div className="im-bar">
                    <div style={{ width: `${Math.round(progress(running) * 100)}%` }} />
                  </div>
                  <div className="dim">
                    {run && catalogName(cats.find((c) => c.path === run.path) ?? { path: run.path, modified: 0 }).title}: {phaseText(running)}
                  </div>
                </div>
              )}
              {result && <Summary summary={result} />}
              {!result && preview && (
                <>
                  <div className="lr-sum">
                    {headline(preview.summary)}
                    {stale && <span className="warn-text"> Choices changed since this preview: preview again to update the numbers.</span>}
                  </div>
                  <Folders folders={preview.summary.folders} choices={chosen(cat.path)} onChoose={(lr, to) => choose(cat.path, lr, to)} />
                  <details className="im-section">
                    <summary className="im-title">Everything this import would do</summary>
                    <Summary summary={preview.summary} />
                  </details>
                </>
              )}
              {!result && !preview && !busy && (
                <div className="dim">Preview reads the catalog and shows, per Lightroom folder, where its photos are on this computer. Nothing changes until you import.</div>
              )}
            </>
          )}
          {err && <div className="err">{err}</div>}
        </div>
      </div>
      <div className="modal-actions lr-actions">
        <label className="im-keep">
          <input type="checkbox" checked={keepMissing} disabled={busy} onChange={(e) => setKeepMissing(e.target.checked)} />
          Keep photos that can't be found as missing photos
        </label>
        <span className="lr-gap" />
        {cats.length > 1 && (
          <>
            <button disabled={busy} onClick={() => all(true)} title="Preview every catalog, oldest first">
              Preview all
            </button>
            <button disabled={busy} onClick={() => all(false)} title="Import every catalog, oldest first, so the newest marks win">
              Import all
            </button>
          </>
        )}
        <button disabled={busy} onClick={onClose}>
          Close
        </button>
        {cat && (
          <button disabled={busy || !cat.exists} onClick={() => start({ path: cat.path, dry: true, queue: [] })}>
            {preview ? "Preview again" : "Preview"}
          </button>
        )}
        {cat && (
          <button className="primary" disabled={busy || !cat.exists} onClick={() => start({ path: cat.path, dry: false, queue: [] })}>
            Import
          </button>
        )}
      </div>
    </Modal>
  );
}

/** A path typed in or picked, read by the core before it is kept. */
function AddCatalog({ disabled, onAdded, onError }: { disabled: boolean; onAdded: (list: SavedCatalog[], path: string) => void; onError: (e: unknown) => void }) {
  const [open, setOpen] = useState(false);
  const [path, setPath] = useState("");
  const [reading, setReading] = useState(false);
  const add = (p: string) => {
    if (!p.trim()) return;
    setReading(true);
    addCatalog(p.trim())
      .then((list) => (onAdded(list, p.trim()), setOpen(false), setPath("")), onError)
      .finally(() => setReading(false));
  };
  const browse = () => window.nr?.pickFile?.().then((p) => p && setPath(p));
  if (!open)
    return (
      <button className="lr-add" disabled={disabled} onClick={() => setOpen(true)}>
        + Add catalog…
      </button>
    );
  return (
    <div className="lr-addbox">
      <input autoFocus value={path} disabled={reading} placeholder="/path/to/Lightroom Catalog.lrcat" spellCheck={false} onChange={(e) => setPath(e.target.value)} onKeyDown={(e) => e.key === "Enter" && add(path)} />
      <div className="modal-row">
        {window.nr?.pickFile && (
          <button disabled={reading} onClick={browse}>
            Browse…
          </button>
        )}
        <button className="primary" disabled={reading || !path.trim()} onClick={() => add(path)}>
          {reading ? "Reading…" : "Add"}
        </button>
        <button disabled={reading} onClick={() => setOpen(false)}>
          Cancel
        </button>
      </div>
    </div>
  );
}
