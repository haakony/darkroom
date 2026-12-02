import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { thumbUrl, type ViewData } from "../api/client";
import { color, flag, rating } from "../library/marks";
import { centerOffset, stripWindow } from "../loupe/geometry";

interface Props {
  view: ViewData;
  version: number;
  focus: number;
  selection: Set<number>;
  /** Thumbnail versions seen since develop opened, so edited thumbnails refresh. */
  vers: Map<number, number>;
  onPick(index: number, e: React.MouseEvent): void;
}

/** The loupe filmstrip's virtual layout with versioned thumbnails, so edits show at once. */
export function Strip({ view, version, focus, selection, vers, onPick }: Props) {
  const box = useRef<HTMLDivElement>(null);
  const [size, setSize] = useState({ w: 0, h: 0 });
  const [offset, setOffset] = useState(0);
  const cell = size.h;
  const max = Math.max(0, view.count * cell - size.w);

  useLayoutEffect(() => {
    const ro = new ResizeObserver(([e]) => setSize({ w: e.contentRect.width, h: e.contentRect.height }));
    ro.observe(box.current!);
    return () => ro.disconnect();
  }, []);
  useLayoutEffect(() => {
    if (cell > 0) setOffset(centerOffset(focus, cell, size.w, view.count));
  }, [focus, cell, size.w, view.count]);
  useEffect(() => {
    const el = box.current!;
    const onWheel = (e: WheelEvent) => {
      e.preventDefault();
      const d = Math.abs(e.deltaX) > Math.abs(e.deltaY) ? e.deltaX : e.deltaY;
      setOffset((o) => Math.min(max, Math.max(0, o + d * (e.deltaMode === 1 ? 40 : 1))));
    };
    el.addEventListener("wheel", onWheel, { passive: false });
    return () => el.removeEventListener("wheel", onWheel);
  }, [max]);

  void version;
  const { first, last } = stripWindow(offset, size.w, cell, view.count);
  const cells = [];
  for (let i = first; i < last; i++) {
    const id = view.ids[i];
    const info = view.info[i];
    const cls = ["lp-cell", i === focus && "focus", selection.has(i) && "sel", flag(info) === "reject" && "rejected"];
    cells.push(
      <div
        key={i % 512}
        className={cls.filter(Boolean).join(" ")}
        style={{ transform: `translateX(${i * cell - offset}px)`, width: cell, height: cell }}
        onMouseDown={(e) => e.button === 0 && onPick(i, e)}
      >
        <div className="lp-cell-frame" style={{ background: color(info) }}>
          <img key={`${id}-${vers.get(id) ?? 0}`} src={thumbUrl(id, vers.get(id))} alt="" draggable={false} decoding="async" />
        </div>
        <div className="lp-badges">
          {flag(info) !== "none" && <span className={`lp-flag ${flag(info)}`}>{flag(info) === "pick" ? "⚑" : "✕"}</span>}
          {rating(info) > 0 && <span className="lp-stars">{"★".repeat(rating(info))}</span>}
        </div>
      </div>,
    );
  }
  return (
    <div ref={box} className="lp-strip dv-strip">
      {cells}
    </div>
  );
}
