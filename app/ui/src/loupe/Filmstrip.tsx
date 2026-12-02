import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { thumbUrl, type ViewData } from "../api/client";
import { thumbVers } from "../library/useCoreEvents";
import { color, flag, label, LABEL_COLORS, rating } from "../library/marks";
import { centerOffset, stripWindow } from "./geometry";

interface Props {
  view: ViewData;
  version: number;
  focus: number;
  /** Frames [start, end) of the view; the whole view when absent. */
  range?: [number, number];
  vertical?: boolean;
  selection?: Set<number>;
  /** Outlined as current when it differs from focus (compare's candidate, cull's pane). */
  marked?: number[];
  numbered?: boolean;
  onPick(index: number): void;
}

/** Virtual strip of equal cells: renders only what is on screen, whatever the view's size. */
export function Filmstrip({ view, version, focus, range, vertical, selection, marked, numbered, onPick }: Props) {
  const box = useRef<HTMLDivElement>(null);
  const [size, setSize] = useState({ w: 0, h: 0 });
  const [offset, setOffset] = useState(0);
  const [start, end] = range ?? [0, view.count];
  const count = Math.max(0, end - start);
  const cell = vertical ? Math.round(size.w * 0.72) : size.h;
  const length = vertical ? size.h : size.w;
  const max = Math.max(0, count * cell - length);

  useLayoutEffect(() => {
    const el = box.current!;
    const ro = new ResizeObserver(([e]) => setSize({ w: e.contentRect.width, h: e.contentRect.height }));
    ro.observe(el);
    return () => ro.disconnect();
  }, []);

  useLayoutEffect(() => {
    if (cell > 0) setOffset(centerOffset(focus - start, cell, length, count));
  }, [focus, start, count, cell, length]);

  useEffect(() => {
    const el = box.current!;
    const onWheel = (e: WheelEvent) => {
      e.preventDefault();
      const d = Math.abs(e.deltaX) > Math.abs(e.deltaY) ? e.deltaX : e.deltaY;
      const px = d * (e.deltaMode === 1 ? 40 : e.deltaMode === 2 ? length : 1);
      setOffset((o) => Math.min(max, Math.max(0, o + px)));
    };
    el.addEventListener("wheel", onWheel, { passive: false });
    return () => el.removeEventListener("wheel", onWheel);
  }, [max, length]);

  const { first, last } = stripWindow(offset, length, cell, count);
  const cells = [];
  void version;
  for (let k = first; k < last; k++) {
    const i = start + k;
    const id = view.ids[i];
    const info = view.info[i];
    const f = flag(info);
    const pos = k * cell - offset;
    const cls = [
      "lp-cell",
      i === focus && "focus",
      marked?.includes(i) && i !== focus && "marked",
      selection?.has(i) && "sel",
      f === "reject" && "rejected",
    ];
    cells.push(
      <div
        key={i % 512}
        className={cls.filter(Boolean).join(" ")}
        style={{ transform: vertical ? `translateY(${pos}px)` : `translateX(${pos}px)`, width: vertical ? "100%" : cell, height: cell }}
        onMouseDown={(e) => e.button === 0 && onPick(i)}
      >
        <div className="lp-cell-frame" style={{ background: color(info) }}>
          <img key={`${id}-${thumbVers.get(id) ?? 0}`} src={thumbUrl(id, thumbVers.get(id))} alt="" draggable={false} decoding="async" />
        </div>
        <div className="lp-badges">
          {numbered && <span className="lp-num">{k + 1}</span>}
          {f !== "none" && <span className={`lp-flag ${f}`}>{f === "pick" ? "⚑" : "✕"}</span>}
          {rating(info) > 0 && <span className="lp-stars">{"★".repeat(rating(info))}</span>}
          {label(info) > 0 && <span className="lp-dot" style={{ background: LABEL_COLORS[label(info)] }} />}
        </div>
      </div>,
    );
  }
  return (
    <div ref={box} className={vertical ? "lp-strip vertical" : "lp-strip"}>
      {cells}
    </div>
  );
}
