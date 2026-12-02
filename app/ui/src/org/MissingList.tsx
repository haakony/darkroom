import { useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { fetchPhoto, thumbUrl, type PhotoInfo, type ViewData } from "../api/client";
import { color } from "../library/marks";

const ROW = 56;

interface Props {
  view: ViewData;
  focus: number;
  selection: Set<number>;
  onPointer: (index: number, e: React.MouseEvent) => void;
  onLocate: (index: number, info: PhotoInfo | undefined) => void;
  onForget: (indices: number[]) => void;
}

/** "Missing files" source: one row per missing photo with Locate… and Forget, virtualised. */
export function MissingList({ view, focus, selection, onPointer, onLocate, onForget }: Props) {
  const box = useRef<HTMLDivElement>(null);
  // Paths change on relink, and a relink refetches the view: keep infos per view.
  const infos = useMemo(() => new Map<number, PhotoInfo>(), [view]);
  const [top, setTop] = useState(0);
  const [h, setH] = useState(600);
  const [, setTick] = useState(0);
  useLayoutEffect(() => {
    const el = box.current!;
    setH(el.clientHeight);
    const ro = new ResizeObserver(() => setH(el.clientHeight));
    ro.observe(el);
    return () => ro.disconnect();
  }, []);
  const first = Math.max(0, Math.floor(top / ROW) - 4);
  const last = Math.min(view.count, Math.ceil((top + h) / ROW) + 4);
  useEffect(() => {
    let live = true;
    const want: number[] = [];
    for (let i = first; i < last; i++) if (!infos.has(view.ids[i])) want.push(view.ids[i]);
    Promise.all(want.map((id) => fetchPhoto(id).then((p) => infos.set(id, p), () => {}))).then(() => live && want.length && setTick((t) => t + 1));
    return () => void (live = false);
  }, [first, last, view]);
  useEffect(() => {
    const el = box.current;
    if (!el || focus < 0) return;
    const y = focus * ROW;
    if (y < el.scrollTop) el.scrollTop = y;
    else if (y + ROW > el.scrollTop + el.clientHeight) el.scrollTop = y + ROW - el.clientHeight;
  }, [focus]);

  const rows = [];
  for (let i = first; i < last; i++) {
    const id = view.ids[i];
    const p = infos.get(id);
    rows.push(
      <div
        key={id}
        className={`miss-row${selection.has(i) ? " sel" : ""}${focus === i ? " focus" : ""}`}
        style={{ transform: `translateY(${i * ROW}px)` }}
        onMouseDown={(e) => onPointer(i, e)}
      >
        <div className="miss-thumb" style={{ background: color(view.info[i]) }}>
          <img src={thumbUrl(id, p?.thumb_ver)} alt="" draggable={false} onError={(e) => (e.currentTarget.style.visibility = "hidden")} />
          <span className="miss-q">?</span>
        </div>
        <div className="miss-text">
          <div className="miss-name">{p?.file_name ?? "…"}</div>
          <div className="miss-path dim">{p ? p.path : ""}</div>
        </div>
        <button onClick={() => onLocate(i, p)}>Locate…</button>
        <button onClick={() => onForget([i])}>Forget</button>
      </div>,
    );
  }
  const n = view.count;
  const sel = selection.size;
  return (
    <div className="missing">
      <div className="miss-head">
        <b>
          {n.toLocaleString()} missing file{n === 1 ? "" : "s"}
        </b>
        <span className="dim">
          Their marks, keywords and albums are kept. Locate a file that moved, relink a whole folder from its root in Folders, or forget
          photos that are gone for good.
        </span>
        <span className="spacer" />
        {sel > 0 && <button onClick={() => onForget([...selection])}>Forget {sel.toLocaleString()} selected…</button>}
        <button onClick={() => onForget(Array.from({ length: n }, (_, i) => i))} disabled={!n}>
          Forget all…
        </button>
      </div>
      <div className="miss-list" ref={box} onScroll={(e) => setTop(e.currentTarget.scrollTop)}>
        <div style={{ height: n * ROW, position: "relative" }}>{rows}</div>
        {!n && <div className="empty">No missing files.</div>}
      </div>
    </div>
  );
}
