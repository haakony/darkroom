import { placeName, type Flag, type MarkChange, type PhotoInfo, type PhotoPerson } from "../api/client";
import { LABEL_COLORS, LABELS, flag, label, rating } from "./marks";

interface Props {
  /** Packed info of the focused photo, or null when the view is empty. */
  marks: number | null;
  count: number;
  info: PhotoInfo | null;
  onMark: (change: MarkChange) => void;
  /** The keyword section (field and chips), placed under the marks. */
  keywords?: React.ReactNode;
  onLocate?: () => void;
  /** Catalog setting; when off the sidecar line says so. */
  xmpWrite?: boolean;
  /** Filter the library to a person named on the photo. */
  onPerson?: (p: PhotoPerson) => void;
}

const XMP_TEXT = {
  none: "No sidecar yet",
  read: "Read from sidecar",
  written: "Written to sidecar",
  failed: "Could not write the sidecar",
};

function sidecarText(info: PhotoInfo, on: boolean): string {
  if (info.synthetic) return "None (synthetic photo)";
  const s = XMP_TEXT[info.xmp ?? "none"];
  return on || info.xmp === "failed" ? s : `${s} · auto-write off`;
}

const shutterText = (s: number) => (s >= 1 ? `${+s.toFixed(1)} s` : `1/${Math.round(1 / s)} s`);
const time = (t: number) => new Date(t * 1000).toISOString().replace("T", " ").slice(0, 19);

function camera(info: PhotoInfo): [string, string][] {
  const out: [string, string][] = [];
  if (info.camera) out.push(["Camera", info.camera]);
  if (info.lens) out.push(["Lens", info.lens]);
  const exposure = [
    info.aperture ? `f/${+info.aperture.toFixed(1)}` : "",
    info.shutter ? shutterText(info.shutter) : "",
    info.iso ? `ISO ${info.iso}` : "",
  ].filter(Boolean);
  if (exposure.length) out.push(["Exposure", exposure.join("  ·  ")]);
  if (info.focal) out.push(["Focal", `${+info.focal.toFixed(1)} mm`]);
  return out;
}

/** Quick marks for the selection (or focused photo), then camera and file details. */
export function RightPanel({ marks, count, info, onMark, keywords, onLocate, xmpWrite = true, onPerson }: Props) {
  const r = marks === null ? 0 : rating(marks);
  const f: Flag = marks === null ? "none" : flag(marks);
  const l = marks === null ? 0 : label(marks);
  const off = marks === null;
  const cam = info ? camera(info) : [];
  return (
    <div className="right-inner">
      <div className="panel-title">Quick marks{count > 1 ? ` · ${count.toLocaleString()} photos` : ""}</div>
      <div className="qm">
        <div className="qm-row" title="Rating (0-5)">
          {[1, 2, 3, 4, 5].map((n) => (
            <button key={n} disabled={off} className={`star${n <= r ? " on" : ""}`} onClick={() => onMark({ rating: n === r ? 0 : n })}>
              ★
            </button>
          ))}
        </div>
        <div className="qm-row">
          {(["pick", "reject", "none"] as Flag[]).map((x) => (
            <button key={x} disabled={off} className={`chip${f === x ? " on" : ""}`} onClick={() => onMark({ flag: x })} title={`${x} (${x === "pick" ? "P" : x === "reject" ? "X" : "U"})`}>
              {x === "pick" ? "⚑ Pick" : x === "reject" ? "✕ Reject" : "Clear"}
            </button>
          ))}
        </div>
        <div className="qm-row" title="Colour label (6-9)">
          {[1, 2, 3, 4, 5].map((n) => (
            <button
              key={n}
              disabled={off}
              className={`swatch${l === n ? " on" : ""}`}
              style={{ background: LABEL_COLORS[n] }}
              title={LABELS[n]}
              onClick={() => onMark({ label: l === n ? 0 : n })}
            />
          ))}
        </div>
      </div>
      {keywords && (
        <>
          <div className="panel-title">Keywords{count > 1 ? ` · ${count.toLocaleString()} photos` : ""}</div>
          {keywords}
        </>
      )}
      <div className="panel-title">Camera</div>
      {cam.length ? (
        <dl className="meta">
          {cam.map(([k, v]) => [<dt key={k}>{k}</dt>, <dd key={`${k}v`}>{v}</dd>])}
        </dl>
      ) : (
        <div className="dim pad">{info ? "No camera data" : "No photo selected"}</div>
      )}
      <div className="panel-title">File</div>
      {info?.missing && (
        <div className="miss-note">
          <span className="miss-dot">?</span> File missing
          {onLocate && <button onClick={onLocate}>Locate…</button>}
        </div>
      )}
      {info ? (
        <dl className="meta">
          <dt>Name</dt>
          <dd>{info.file_name}</dd>
          <dt>Captured</dt>
          <dd>{info.capture_time ? time(info.capture_time) : "—"}</dd>
          <dt>Size</dt>
          <dd>{info.width && info.height ? `${info.width} × ${info.height}` : "—"}</dd>
          <dt>Format</dt>
          <dd>{info.format.toUpperCase()}</dd>
          <dt>Folder</dt>
          <dd className="path">{info.path}</dd>
          {info.place && (
            <>
              <dt>Place</dt>
              <dd>{placeName(info.place)}</dd>
            </>
          )}
          {!!info.people?.length && (
            <>
              <dt>People</dt>
              <dd>
                {info.people.map((p, i) => (
                  <span key={p.id}>
                    {i > 0 && ", "}
                    {onPerson ? (
                      <button className="person-link" title={`Show photos of ${p.name}`} onClick={() => onPerson(p)}>
                        {p.name}
                      </button>
                    ) : (
                      p.name
                    )}
                  </span>
                ))}
              </dd>
            </>
          )}
          {info.stack && (
            <>
              <dt>Stack</dt>
              <dd>
                {info.stack.count} photos{info.stack.top === info.id ? " · top" : ""}
              </dd>
            </>
          )}
          <dt>Sidecar</dt>
          <dd className={info.xmp === "failed" ? "err" : undefined}>{sidecarText(info, xmpWrite)}</dd>
        </dl>
      ) : (
        <div className="dim pad">—</div>
      )}
    </div>
  );
}
