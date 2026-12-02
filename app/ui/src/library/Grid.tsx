import { useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { thumbUrl, type ViewData } from "../api/client";
import { cellTop, computeLayout, sectionOfIndex, visibleItems, type Layout } from "./layout";
import { LABEL_COLORS, color, flag, label, rating } from "./marks";
import { Scrubber } from "./Scrubber";

const POOL = 4096;

interface Props {
  view: ViewData;
  version: number;
  cellSize: number;
  focus: number;
  selection: Set<number>;
  onPointer: (index: number, e: React.MouseEvent) => void;
  onOpen: (index: number) => void;
  onLayout: (l: Layout) => void;
}

/** Virtual grid with its own scroll position, so a million photos never hit browser height limits. */
export function Grid({ view, version, cellSize, focus, selection, onPointer, onOpen, onLayout }: Props) {
  const box = useRef<HTMLDivElement>(null);
  const [size, setSize] = useState({ w: 800, h: 600 });
  const [offset, setOffset] = useState(0);
  const [fast, setFast] = useState(false);
  const anchor = useRef(0);
  const fastTimer = useRef(0);

  useLayoutEffect(() => {
    const el = box.current!;
    const ro = new ResizeObserver(([e]) => setSize({ w: e.contentRect.width, h: e.contentRect.height }));
    ro.observe(el);
    return () => ro.disconnect();
  }, []);

  const layout = useMemo(() => computeLayout(view.sections, Math.max(100, size.w), cellSize), [view, size.w, cellSize]);
  const maxOffset = Math.max(0, layout.total - size.h);
  const clamp = (y: number) => Math.min(maxOffset, Math.max(0, y));

  useEffect(() => {
    onLayout(layout);
  }, [layout, onLayout]);
  useLayoutEffect(() => {
    if (!view.count) return setOffset(0);
    const i = Math.min(anchor.current, view.count - 1);
    const sec = layout.sections[sectionOfIndex(layout, i)];
    const firstRow = i - sec.start < layout.cols && sec.label;
    setOffset(clamp(cellTop(layout, i) - (firstRow ? layout.header : 0)));
  }, [layout]);
  useEffect(() => {
    anchor.current = 0;
    setOffset(0);
  }, [view]);

  const moveTo = (y: number) => {
    setOffset((old) => {
      const next = clamp(y);
      if (Math.abs(next - old) > size.h * 0.75) {
        setFast(true);
        clearTimeout(fastTimer.current);
        fastTimer.current = window.setTimeout(() => setFast(false), 150);
      }
      return next;
    });
  };
  const moveBy = (dy: number) => setOffset((old) => clamp(old + dy));

  useEffect(() => {
    const el = box.current!;
    const onWheel = (e: WheelEvent) => {
      e.preventDefault();
      moveBy(e.deltaY * (e.deltaMode === 1 ? 40 : e.deltaMode === 2 ? size.h : 1));
    };
    el.addEventListener("wheel", onWheel, { passive: false });
    return () => el.removeEventListener("wheel", onWheel);
  });

  useEffect(() => {
    if (focus < 0 || focus >= view.count) return;
    const top = cellTop(layout, focus);
    if (top < offset) moveTo(top - (layout.sections[sectionOfIndex(layout, focus)].label ? layout.header : 0));
    else if (top + layout.cell > offset + size.h) moveTo(top + layout.cell - size.h);
  }, [focus]);

  const items = visibleItems(layout, offset, size.h, layout.cell);
  const firstCell = items.find((i) => i.kind === "cell" && i.top + layout.cell > offset);
  if (firstCell?.kind === "cell") anchor.current = firstCell.index;
  void version;

  return (
    <div className="grid-wrap">
      <div className="grid" ref={box} tabIndex={-1}>
        {items.map((it) => {
          const y = it.top - offset;
          if (it.kind === "header") {
            const sec = layout.sections[it.section];
            return (
              <div key={`h${it.section}`} className="sec-head" style={{ transform: `translateY(${y}px)` }}>
                <span>{sec.label}</span>
                <span className="sec-count">{sec.count.toLocaleString()}</span>
              </div>
            );
          }
          const id = view.ids[it.index];
          const info = view.info[it.index];
          const f = flag(info);
          const cls = ["cell", selection.has(it.index) && "sel", focus === it.index && "focus", f === "reject" && "rejected"];
          return (
            <div
              key={it.index % POOL}
              className={cls.filter(Boolean).join(" ")}
              style={{ transform: `translate(${it.left}px, ${y}px)`, width: layout.cell, height: layout.cell }}
              onMouseDown={(e) => onPointer(it.index, e)}
              onDoubleClick={() => onOpen(it.index)}
            >
              <div className="frame" style={{ background: color(info) }}>
                {!fast && <img key={id} src={thumbUrl(id)} draggable={false} decoding="async" alt="" />}
              </div>
              <div className="badges">
                {f !== "none" && <span className={`flag ${f}`}>{f === "pick" ? "⚑" : "✕"}</span>}
                {rating(info) > 0 && <span className="stars">{"★".repeat(rating(info))}</span>}
                {label(info) > 0 && <span className="label-dot" style={{ background: LABEL_COLORS[label(info)] }} />}
              </div>
            </div>
          );
        })}
        {!view.count && <div className="empty">No photos match this filter.</div>}
      </div>
      <Scrubber layout={layout} offset={offset} height={size.h} onScrub={moveTo} />
    </div>
  );
}
