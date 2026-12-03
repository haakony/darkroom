import "./import.css";
import { useEffect, useRef, useState } from "react";
import { connectEvents, fetchImport, startImport, type ImportEvent, type ImportJob } from "../api/client";
import { Modal } from "../org/Dialogs";
import { headline, LIST_CAP, phaseText, progress, summarySections, unmappedGroups } from "./summary";

const POLL_MS = 700;

/** Runs one import job to its end: job events for progress, polling as the fallback. */
function useJob(job: number | null, onEnd: (j: ImportJob) => void) {
  const [state, setState] = useState<ImportJob | null>(null);
  const end = useRef(onEnd);
  end.current = onEnd;
  useEffect(() => {
    if (job === null) return setState(null);
    let live = true;
    let timer = 0;
    const poll = () =>
      fetchImport(job).then(
        (j) => {
          if (!live) return;
          setState(j);
          if (j.state === "running") timer = window.setTimeout(poll, POLL_MS);
          else ((live = false), end.current(j));
        },
        () => live && (timer = window.setTimeout(poll, POLL_MS * 2)),
      );
    const stop = connectEvents((e) => {
      const ev = e as unknown as ImportEvent;
      if (!live || ev.type !== "job" || ev.kind !== "import" || ev.job !== job) return;
      setState((s) => s && { ...s, phase: ev.phase, done: ev.done, total: ev.total });
      if (ev.state !== "running") (clearTimeout(timer), poll());
    });
    poll();
    return () => {
      live = false;
      clearTimeout(timer);
      stop();
    };
  }, [job]);
  return state;
}

type Step = "path" | "preview" | "result";

/** Lightroom Classic catalog import: a dry run with its summary first, then the import. */
export function ImportDialog({ onClose }: { onClose: () => void }) {
  const [path, setPath] = useState("");
  const [keepMissing, setKeepMissing] = useState(true);
  const [step, setStep] = useState<Step>("path");
  const [job, setJob] = useState<number | null>(null);
  const [done, setDone] = useState<ImportJob | null>(null);
  const [err, setErr] = useState("");
  const running = useJob(job, (j) => {
    setJob(null);
    if (j.state === "failed") return setErr(j.error ?? "The import failed");
    setDone(j);
    setStep(j.dry_run ? "preview" : "result");
  });
  const busy = job !== null;

  const start = (dry: boolean) => {
    setErr("");
    startImport(path.trim(), dry, keepMissing).then(setJob, (e) => setErr(String((e as Error).message ?? e)));
  };
  const pick = () => window.nr?.pickFile?.().then((p) => p && (setPath(p), setStep("path"), setDone(null)));
  const summary = done?.summary;

  return (
    <Modal title={step === "result" ? "Lightroom catalog imported" : "Import a Lightroom catalog"} onClose={busy ? () => {} : onClose} wide>
      {step !== "result" && (
        <div className="modal-row">
          <input
            autoFocus
            value={path}
            disabled={busy}
            placeholder="/path/to/Lightroom Catalog.lrcat"
            spellCheck={false}
            onChange={(e) => (setPath(e.target.value), setStep("path"), setDone(null))}
            onKeyDown={(e) => e.key === "Enter" && path.trim() && !busy && start(true)}
          />
          {window.nr?.pickFile && (
            <button disabled={busy} onClick={pick}>
              Choose…
            </button>
          )}
        </div>
      )}
      {step !== "result" && (
        <label className="modal-row im-keep">
          <input
            type="checkbox"
            checked={keepMissing}
            disabled={busy}
            onChange={(e) => (setKeepMissing(e.target.checked), setStep("path"), setDone(null))}
          />
          Keep photos that can't be found as missing photos
        </label>
      )}
      {step === "path" && !busy && (
        <div className="modal-body dim">
          Reads ratings, flags, colour labels, keywords, collections and stacks from a Lightroom Classic catalog. Photos stay where they are; the catalog file
          is only read. Photos Lightroom knew at another path, such as on another computer, are found by file name and capture time. Preview shows what
          would change before anything does.
        </div>
      )}
      {busy && running && (
        <div className="im-progress">
          <div className="im-bar">
            <div style={{ width: `${Math.round(progress(running) * 100)}%` }} />
          </div>
          <div className="dim">{phaseText(running)}</div>
        </div>
      )}
      {summary && !busy && <Summary summary={summary} />}
      {err && <div className="err modal-body">{err}</div>}
      <div className="modal-actions">
        {step === "result" ? (
          <button className="primary" onClick={onClose}>
            Done
          </button>
        ) : (
          <>
            <button disabled={busy} onClick={onClose}>
              Cancel
            </button>
            {step === "preview" ? (
              <button className="primary" disabled={busy} onClick={() => start(false)}>
                Import
              </button>
            ) : (
              <button className="primary" disabled={busy || !path.trim()} onClick={() => start(true)}>
                Preview
              </button>
            )}
          </>
        )}
      </div>
    </Modal>
  );
}

function Summary({ summary }: { summary: NonNullable<ImportJob["summary"]> }) {
  const groups = unmappedGroups(summary);
  const unmapped = summary.files.unmapped.length;
  return (
    <div className="im-summary">
      <div className="im-headline">{headline(summary)}</div>
      {summarySections(summary).map((s) => (
        <section key={s.title} className="im-section">
          <div className="im-title">{s.title}</div>
          {s.rows.map((r, i) => (
            <div key={i} className={`im-row${r.warn ? " warn" : ""}`}>
              <span className="im-label" title={r.full}>
                {r.label}
              </span>
              <span className="im-value">{r.value}</span>
            </div>
          ))}
          {s.items && s.items.length > 0 && (
            <ul className="im-items">
              {s.items.map((t, i) => (
                <li key={i}>{t}</li>
              ))}
              {!!s.more && <li className="dim">…and {s.more.toLocaleString()} more</li>}
            </ul>
          )}
        </section>
      ))}
      {unmapped > 0 && (
        <details className="im-section im-unmapped">
          <summary className="im-title">
            Files not matched ({unmapped.toLocaleString()}
            {unmapped >= LIST_CAP ? "+, first ones listed" : ""})
          </summary>
          {groups.map((g) => (
            <div key={g.reason}>
              <div className="dim im-reason">
                {g.reason} · {g.paths.length.toLocaleString()}
              </div>
              <ul className="im-items mono">
                {g.paths.map((p) => (
                  <li key={p}>{p}</li>
                ))}
              </ul>
            </div>
          ))}
        </details>
      )}
      <div className="dim im-foot">Lightroom catalog version {summary.version || "unknown"}</div>
    </div>
  );
}
