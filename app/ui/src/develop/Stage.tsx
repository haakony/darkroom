import { useLayoutEffect, useRef, useState, type ReactNode } from "react";
import { Loading } from "../loupe/common";
import { fitRect } from "../loupe/geometry";
import { dragHandle, quad, type Handle } from "./crop";
import type { Crop } from "./doc";

export const MAX_EDGE = 2048;

export interface Shown {
  id: number;
  url: string;
  /** performance.now() of the input that asked for this render, for the latency measure. */
  inputAt?: number;
}

interface Props {
  id: number;
  /** Width / height of the whole (uncropped) image and of the next render. */
  aspect: number;
  target: number;
  placeholder: string;
  image: (Shown & { w: number; h: number }) | null;
  onEdge(edge: number): void;
  crop?: { value: Crop; ratio: number | null; onChange(c: Crop, done: boolean): void };
  children?: ReactNode;
}

/** The photo, fitted; renders are asked for at the device-pixel size of the fitted rect. */
export function Stage({ id, aspect, target, placeholder, image, onEdge, crop, children }: Props) {
  const box = useRef<HTMLDivElement>(null);
  const [size, setSize] = useState({ w: 0, h: 0 });
  useLayoutEffect(() => {
    const ro = new ResizeObserver(([e]) => setSize({ w: e.contentRect.width, h: e.contentRect.height }));
    ro.observe(box.current!);
    return () => ro.disconnect();
  }, []);
  const mine = image?.id === id ? image : null;
  const fit = fitRect(size.w, size.h, mine && mine.h ? mine.w / mine.h : target);
  const want = fitRect(size.w, size.h, target);
  const dpr = window.devicePixelRatio || 1;
  const edge = Math.min(MAX_EDGE, Math.ceil((Math.max(want.w, want.h) * dpr) / 32) * 32);
  useLayoutEffect(() => {
    if (edge > 0) onEdge(edge);
  }, [edge]);
  useLayoutEffect(() => {
    if (!image?.inputAt) return;
    const at = image.inputAt;
    requestAnimationFrame(() => requestAnimationFrame(() => performance.measure("nr-develop-input-to-paint", { start: at, end: performance.now() })));
  }, [image]);
  return (
    <div ref={box} className="dv-stage">
      {size.w > 0 && (
        <div className="dv-photo" style={{ left: fit.x, top: fit.y, width: fit.w, height: fit.h }}>
          {!mine && <img src={placeholder} alt="" draggable={false} />}
          {mine && <img src={mine.url} alt="" draggable={false} />}
          {crop && <CropOverlay w={fit.w} h={fit.h} aspect={aspect} {...crop} />}
        </div>
      )}
      {size.w > 0 && !mine && <Loading text="Loading photo…" />}
      {children}
    </div>
  );
}

/** Pointer capture, which throws for synthetic pointers; dragging still works without it. */
export function capture(el: Element, id: number) {
  try {
    el.setPointerCapture(id);
  } catch {
    /* no such pointer */
  }
}

const HANDLES: [Handle, number, number][] = [
  ["nw", -1, -1],
  ["n", 0, -1],
  ["ne", 1, -1],
  ["e", 1, 0],
  ["se", 1, 1],
  ["s", 0, 1],
  ["sw", -1, 1],
  ["w", -1, 0],
];

function CropOverlay({ w, h, aspect, value, ratio, onChange }: { w: number; h: number; aspect: number } & NonNullable<Props["crop"]>) {
  const drag = useRef<{ h: Handle; x: number; y: number; start: Crop } | null>(null);
  const q = quad(value, aspect).map(([x, y]) => [x * h, y * h] as const);
  const at = (u: number, v: number) => {
    // a point of the crop at (u, v) in -1..1 of its own axes
    const top = [q[0][0] + ((u + 1) / 2) * (q[1][0] - q[0][0]), q[0][1] + ((u + 1) / 2) * (q[1][1] - q[0][1])];
    const bot = [q[3][0] + ((u + 1) / 2) * (q[2][0] - q[3][0]), q[3][1] + ((u + 1) / 2) * (q[2][1] - q[3][1])];
    return [top[0] + ((v + 1) / 2) * (bot[0] - top[0]), top[1] + ((v + 1) / 2) * (bot[1] - top[1])] as const;
  };
  const poly = q.map((p) => p.join(",")).join(" ");
  const start = (hd: Handle) => (e: React.PointerEvent) => {
    if (e.button !== 0) return;
    e.stopPropagation();
    drag.current = { h: hd, x: e.clientX, y: e.clientY, start: value };
    capture((e.currentTarget as Element).closest("svg")!, e.pointerId);
  };
  const move = (e: React.PointerEvent, done = false) => {
    const d = drag.current;
    if (!d) return;
    onChange(dragHandle(d.start, d.h, (e.clientX - d.x) / h, (e.clientY - d.y) / h, ratio, aspect), done);
    if (done) drag.current = null;
  };
  const thirds = [-1 / 3, 1 / 3];
  return (
    <svg className="dv-crop" width={w} height={h} onPointerMove={(e) => move(e)} onPointerUp={(e) => move(e, true)} onPointerCancel={(e) => move(e, true)}>
      <path d={`M0,0H${w}V${h}H0Z M${poly.replace(/ /g, " L")}Z`} fillRule="evenodd" className="dv-crop-shade" />
      <polygon points={poly} className="dv-crop-area" onPointerDown={start("move")} />
      {thirds.map((t) => (
        <g key={t} className="dv-crop-third">
          <line x1={at(t, -1)[0]} y1={at(t, -1)[1]} x2={at(t, 1)[0]} y2={at(t, 1)[1]} />
          <line x1={at(-1, t)[0]} y1={at(-1, t)[1]} x2={at(1, t)[0]} y2={at(1, t)[1]} />
        </g>
      ))}
      <polygon points={poly} className="dv-crop-edge" />
      {HANDLES.map(([hd, u, v]) => {
        const [x, y] = at(u, v);
        return <rect key={hd} x={x - 6} y={y - 6} width={12} height={12} className={`dv-crop-handle h-${hd}`} onPointerDown={start(hd)} />;
      })}
    </svg>
  );
}
