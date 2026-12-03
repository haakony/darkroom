import type { Album } from "./api/org";
import { jobKey, jobText, type JobEvent } from "./library/useCoreEvents";

interface Props {
  count: number | null;
  selected: number;
  album: Album | undefined;
  jobs: JobEvent[];
  rootName: (id: number) => string;
  notice: string;
  xmpFail: string;
  onXmpFail: () => void;
  took: number;
  error: string;
  onError: () => void;
  /** Opens the People view; the face-finding job links there. */
  onFaces?: () => void;
}

const KIND = { smart: "Smart album", set: "Set", manual: "Album" };

/** Counts, indexing jobs, notices, sidecar write failures and errors. */
export function StatusBar(p: Props) {
  return (
    <footer className="status">
      <span>{p.count !== null ? `${p.count.toLocaleString()} photos` : ""}</span>
      {p.selected > 0 && <span>{p.selected.toLocaleString()} selected</span>}
      {p.album && (
        <span className="dim">
          {KIND[p.album.kind]} “{p.album.name}”
        </span>
      )}
      {p.jobs.map((j) => {
        const faces = jobKey(j).startsWith("faces:") && p.onFaces;
        return (
          <span key={jobKey(j)} className={`job${faces ? " link" : ""}`} onClick={faces || undefined} title={faces ? "Open People" : undefined}>
            {jobText(j, p.rootName(j.root))}
          </span>
        );
      })}
      {p.notice && <span className="notice">{p.notice}</span>}
      {p.xmpFail && (
        <span className="err xmp-fail" title="The catalog has every change; only the .xmp files are behind. Click to dismiss." onClick={p.onXmpFail}>
          ⚠ {p.xmpFail} ×
        </span>
      )}
      <span className="spacer" />
      <span className="dim">view {p.took.toFixed(0)} ms</span>
      {p.error && (
        <span className="err" onClick={p.onError}>
          {p.error}
        </span>
      )}
    </footer>
  );
}
