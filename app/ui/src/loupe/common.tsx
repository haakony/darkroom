import { useEffect, useRef, useState } from "react";
import { fetchPhoto, type MarkChange, type PhotoInfo, type ViewData } from "../api/client";
import { changeForKey, flag, label, LABEL_COLORS, LABELS, rating } from "../library/marks";
import type { PaneHandle } from "./Pane";
import { NO_ZOOM, type Zoom } from "./geometry";
import { dateText, exposureText, isAppKey, nextInfoMode, type Exif, type InfoMode } from "./picks";

export const aspectOf = (view: ViewData, i: number) => (view.aspect ? view.aspect[i] / 1000 : 1.5);

/** Window keydown for the mounted viewer; App's own keys never reach the handler. */
export function useViewerKeys(handler: (e: KeyboardEvent) => boolean | void) {
  const ref = useRef(handler);
  ref.current = handler;
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const t = e.target;
      if (t instanceof HTMLInputElement || t instanceof HTMLSelectElement || t instanceof HTMLTextAreaElement) return;
      if (isAppKey(e)) return;
      if (ref.current(e)) e.preventDefault();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);
}

/** The keys every viewer shares: Escape, marks on one photo, I and Space. False when not one of them. */
export function commonKey(
  e: KeyboardEvent,
  view: ViewData,
  current: number,
  p: { onExit(): void; onMark(i: number[], c: MarkChange): void; onInfo(): void; onSpace(): void },
): boolean {
  if (e.key === "Escape") return p.onExit(), true;
  if (e.key === " ") return p.onSpace(), true;
  if (e.key.toLowerCase() === "i" && !e.shiftKey) return p.onInfo(), true;
  if (!view.count || e.shiftKey) return false;
  const change = changeForKey(e.key, view.info[current]);
  if (!change) return false;
  p.onMark([current], change);
  return true;
}

let lastInfoMode: InfoMode = 1;
/** Info overlay mode, kept across viewers for the session. */
export function useInfoMode(): [InfoMode, () => void] {
  const [mode, setMode] = useState<InfoMode>(lastInfoMode);
  return [mode, () => setMode((m) => (lastInfoMode = nextInfoMode(m)))];
}

/** Zoom shared by linked panes; Space zooms the pane under the pointer, else the first. */
export function useLinkedZoom(panes: React.RefObject<PaneHandle | null>[]) {
  const [zoom, setZoom] = useState<Zoom>(NO_ZOOM);
  const toggle = () => {
    const hovered = panes.find((r) => r.current?.hovered()) ?? panes.find((r) => r.current);
    if (hovered?.current) setZoom(hovered.current.toggled(zoom));
  };
  return { zoom, setZoom, toggle };
}

const cache = new Map<number, PhotoInfo>();
/** PhotoInfo for a photo id, fetched after a short pause so fast stepping skips the requests. */
export function usePhoto(id: number | undefined, version: number, delay = 80): PhotoInfo | null {
  const [info, setInfo] = useState<PhotoInfo | null>(id !== undefined ? cache.get(id) ?? null : null);
  useEffect(() => {
    if (id === undefined) return setInfo(null);
    setInfo(cache.get(id) ?? null);
    const t = setTimeout(() => {
      fetchPhoto(id).then(
        (p) => {
          cache.set(id, p);
          if (cache.size > 2000) cache.delete(cache.keys().next().value!);
          setInfo(p);
        },
        () => {},
      );
    }, delay);
    return () => clearTimeout(t);
  }, [id, version]);
  return info?.id === id ? info : null;
}

export function MarkBadges({ info }: { info: number }) {
  const f = flag(info);
  const l = label(info);
  return (
    <span className="lp-marks">
      {f !== "none" && <span className={`lp-flag ${f}`}>{f === "pick" ? "⚑ Picked" : "✕ Rejected"}</span>}
      <span className="lp-stars">{"★".repeat(rating(info))}<span className="off">{"★".repeat(5 - rating(info))}</span></span>
      {l > 0 && (
        <span className="lp-label">
          <span className="lp-dot" style={{ background: LABEL_COLORS[l] }} /> {LABELS[l]}
        </span>
      )}
    </span>
  );
}

/** I cycles: off, file + date + marks, camera + lens + exposure. */
export function InfoOverlay({ view, index, mode, version }: { view: ViewData; index: number; mode: InfoMode; version: number }) {
  const photo = usePhoto(mode ? view.ids[index] : undefined, version);
  if (!mode || !view.count) return null;
  const at = `${(index + 1).toLocaleString("en")} of ${view.count.toLocaleString("en")}`;
  if (mode === 1) {
    return (
      <div className="lp-info">
        <div className="lp-info-title">{photo?.file_name ?? "…"}</div>
        <div>{photo ? dateText(photo.capture_time) : " "} · <span className="lp-dimtext">{at}</span></div>
        <MarkBadges info={view.info[index]} />
      </div>
    );
  }
  const exif = photo as (PhotoInfo & Exif) | null;
  const dims = photo?.width && photo.height ? `${photo.width} × ${photo.height}` : "";
  return (
    <div className="lp-info">
      <div className="lp-info-title">{photo ? photo.camera ?? "Unknown camera" : "…"}</div>
      <div>{photo?.lens ?? <span className="lp-dimtext">No lens data</span>}</div>
      <div>{(exif && exposureText(exif)) || <span className="lp-dimtext">No exposure data</span>}</div>
      {dims && <div className="lp-dimtext">{dims} · {photo!.format.toUpperCase()}</div>}
    </div>
  );
}

/** Warm the browser cache with the preview tier of nearby photos. */
export function usePrefetch(view: ViewData, focus: number, urlFor: (id: number) => string, around = [1, -1, 2]) {
  useEffect(() => {
    const t = setTimeout(() => {
      for (const d of around) {
        const i = focus + d;
        if (i >= 0 && i < view.count) new Image().src = urlFor(view.ids[i]);
      }
    }, 150);
    return () => clearTimeout(t);
  }, [view, focus]);
}

/** A corner badge while the real image loads; shown only after a short delay (styles.css). */
export function Loading({ text }: { text: string }) {
  return (
    <div className="img-loading" role="status">
      <span className="img-spin" />
      {text}
    </div>
  );
}
