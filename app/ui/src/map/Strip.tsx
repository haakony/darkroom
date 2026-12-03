import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { thumbUrl } from "../api/client";
import { color, flag, rating } from "../library/marks";
import { centerOffset, stripWindow } from "../loupe/geometry";

interface Props {
  count: number;
  id(i: number): number;
  /** Packed marks and colour, when known. */
  info?(i: number): number;
  focus: number;
  selection: Set<number>;
  onPick(i: number, e: React.MouseEvent): void;
  onDragStart(i: number, e: React.DragEvent): void;
  empty: string;
}

/** Horizontal virtual strip of draggable thumbnails (the loupe's strip look, plus dragging). */
export function Strip({ count, id, info, focus, selection, onPick, onDragStart, empty }: Props) {
  const box = useRef<HTMLDivElement>(null);
  const [size, setSize] = useState({ w: 0, h: 0 });
  const [offset, setOffset] = useState(0);
  const cell = size.h;
  const max = Math.max(0, count * cell - size.w);

  useLayoutEffect(() => {
    const el = box.current!;
    const ro = new ResizeObserver(([e]) => setSize({ w: e.contentRect.width, h: e.contentRect.height }));
    ro.observe(el);
    return () => ro.disconnect();
  }, []);

  useLayoutEffect(() => {
    if (cell > 0 && focus >= 0) setOffset(centerOffset(focus, cell, size.w, count));
  }, [focus, count, cell, size.w]);

  useEffect(() => setOffset((o) => Math.min(o, max)), [max]);

  useEffect(() => {
    const el = box.current!;
    const onWheel = (e: WheelEvent) => {
      e.preventDefault();
      const d = Math.abs(e.deltaX) > Math.abs(e.deltaY) ? e.deltaX : e.deltaY;
      const px = d * (e.deltaMode === 1 ? 40 : e.deltaMode === 2 ? size.w : 1);
      setOffset((o) => Math.min(max, Math.max(0, o + px)));
    };
    el.addEventListener("wheel", onWheel, { passive: false });
    return () => el.removeEventListener("wheel", onWheel);
  }, [max, size.w]);

  const { first, last } = stripWindow(offset, size.w, cell, count);
  const cells = [];
  for (let i = first; i < last; i++) {
    const pid = id(i);
    const inf = info?.(i);
    const cls = ["lp-cell", "mp-cell", i === focus && "focus", selection.has(i) && "sel", inf !== undefined && flag(inf) === "reject" && "rejected"];
    cells.push(
      <div
        key={i % 512}
        className={cls.filter(Boolean).join(" ")}
        style={{ transform: `translateX(${i * cell - offset}px)`, width: cell, height: cell }}
        draggable
        data-id={pid}
        onClick={(e) => onPick(i, e)}
        onDragStart={(e) => onDragStart(i, e)}
      >
        <div className="lp-cell-frame" style={{ background: inf !== undefined ? color(inf) : undefined }}>
          <img key={pid} src={thumbUrl(pid)} alt="" draggable={false} decoding="async" />
        </div>
        {inf !== undefined && rating(inf) > 0 && (
          <div className="lp-badges">
            <span className="lp-stars">{"★".repeat(rating(inf))}</span>
          </div>
        )}
      </div>,
    );
  }
  return (
    <div ref={box} className="lp-strip mp-strip">
      {cells}
      {!count && <div className="mp-strip-empty dim">{empty}</div>}
    </div>
  );
}
