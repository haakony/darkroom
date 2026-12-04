import { forwardRef, useImperativeHandle, useLayoutEffect, useRef, useState, type ReactNode } from "react";
import { fullUrl, previewUrl, thumbUrl } from "../api/client";
import { Loading } from "./common";
import { thumbVers } from "../library/useCoreEvents";
import { FaceOverlay } from "../people/FaceOverlay";
import { useOverlay } from "../people/store";
import { fitRect, NO_ZOOM, pan, tierSize, zoomAt, zoomOrigin, type Zoom } from "./geometry";

export const FULL_EDGE = 3000;

export interface PaneHandle {
  /** The zoom after a Space press: 100% at the pointer if it is over this pane, else centred. */
  toggled(z: Zoom): Zoom;
  hovered(): boolean;
}

interface Props {
  id: number;
  aspect: number;
  color: string;
  zoom: Zoom;
  onZoom(z: Zoom): void;
  dim?: boolean;
  active?: boolean;
  onActivate?(): void;
  children?: ReactNode;
}

/** One photo: thumb, then preview fitted; the full tier at 100% with drag-to-pan when zoomed.
 * F shows face boxes over it (people/FaceOverlay). */
export const Pane = forwardRef<PaneHandle, Props>(function Pane(p, ref) {
  const box = useRef<HTMLDivElement>(null);
  const [size, setSize] = useState({ w: 0, h: 0 });
  const [loaded, setLoaded] = useState({ preview: -1, full: -1 });
  const done = (tier: "preview" | "full") => () => setLoaded((l) => ({ ...l, [tier]: p.id }));
  const [natural, setNatural] = useState<{ id: number; w: number; h: number } | null>(null);
  const pointer = useRef<{ x: number; y: number } | null>(null);
  const drag = useRef<{ x: number; y: number; moved: boolean } | null>(null);
  const faces = useOverlay();

  useLayoutEffect(() => {
    const el = box.current!;
    const ro = new ResizeObserver(([e]) => setSize({ w: e.contentRect.width, h: e.contentRect.height }));
    ro.observe(el);
    return () => ro.disconnect();
  }, []);

  const fit = fitRect(size.w, size.h, p.aspect);
  const dpr = window.devicePixelRatio || 1;
  const nat = natural?.id === p.id ? natural : tierSize(p.aspect, FULL_EDGE);
  const zw = nat.w / dpr;
  const zh = nat.h / dpr;

  const toggledAt = (z: Zoom, at: { x: number; y: number } | null): Zoom => {
    if (z.on) return NO_ZOOM;
    const pt = at ?? { x: size.w / 2, y: size.h / 2 };
    return zoomAt(pt.x, pt.y, size.w, size.h, fit, zw, zh);
  };
  useImperativeHandle(ref, () => ({
    toggled: (z) => toggledAt(z, pointer.current),
    hovered: () => pointer.current !== null,
  }));

  const local = (e: React.MouseEvent) => {
    const r = box.current!.getBoundingClientRect();
    return { x: e.clientX - r.left, y: e.clientY - r.top };
  };
  const onMouseDown = (e: React.MouseEvent) => {
    if (e.button !== 0) return;
    p.onActivate?.();
    // a click that only activates an inactive pane does not also zoom it
    drag.current = { ...local(e), moved: p.active === false };
  };
  const onMouseMove = (e: React.MouseEvent) => {
    const pt = local(e);
    pointer.current = pt;
    const d = drag.current;
    if (!d || !(e.buttons & 1)) return;
    const dx = pt.x - d.x;
    const dy = pt.y - d.y;
    if (!d.moved && Math.hypot(dx, dy) < 4) return;
    d.moved = true;
    if (p.zoom.on) p.onZoom(pan(p.zoom, dx, dy, size.w, size.h, zw, zh));
    drag.current = { ...pt, moved: true };
  };
  const onMouseUp = (e: React.MouseEvent) => {
    const d = drag.current;
    drag.current = null;
    if (d && !d.moved && e.button === 0) p.onZoom(toggledAt(p.zoom, local(e)));
  };

  const z = p.zoom.on && size.w > 0;
  const o = zoomOrigin(p.zoom, size.w, size.h, zw, zh);
  const rect = z ? { x: o.x, y: o.y, w: zw, h: zh } : fit;
  const place = { left: rect.x, top: rect.y, width: rect.w, height: rect.h };
  const cls = ["lp-pane", p.dim && "dim", p.active && "active", z && "zoomed"].filter(Boolean).join(" ");
  return (
    <div
      ref={box}
      className={cls}
      onMouseDown={onMouseDown}
      onMouseMove={onMouseMove}
      onMouseUp={onMouseUp}
      onMouseLeave={() => {
        pointer.current = null;
        drag.current = null;
      }}
    >
      {size.w > 0 && (
        <div className="lp-photo" style={{ ...place, background: p.color }}>
          <img key={`t${p.id}`} src={thumbUrl(p.id, thumbVers.get(p.id))} alt="" draggable={false} />
          <img
            key={`p${p.id}`}
            src={previewUrl(p.id, thumbVers.get(p.id))}
            alt=""
            draggable={false}
            className={loaded.preview === p.id ? "on" : ""}
            onLoad={done("preview")}
            onError={done("preview")}
          />
          {z && (
            <img
              key={`f${p.id}`}
              src={fullUrl(p.id, thumbVers.get(p.id))}
              alt=""
              draggable={false}
              className={loaded.full === p.id ? "on" : ""}
              onLoad={(e) => {
                const im = e.currentTarget;
                setNatural({ id: p.id, w: im.naturalWidth, h: im.naturalHeight });
                setLoaded((l) => ({ ...l, full: p.id }));
              }}
              onError={done("full")}
            />
          )}
          {faces && <FaceOverlay id={p.id} aspect={p.aspect} />}
        </div>
      )}
      {size.w > 0 && loaded.preview !== p.id && <Loading text="Loading photo…" />}
      {z && loaded.preview === p.id && loaded.full !== p.id && <Loading text="Loading full size…" />}
      {p.children}
    </div>
  );
});
