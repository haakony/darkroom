import { useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { thumbUrl, type ViewData } from "../api/client";
import { anchorTop, boxOf, dayTitle, itemsIn, type AnyLayout, type LayoutKind } from "./geometry";
import { computeJustified } from "./justified";
import { computeLayout } from "./layout";
import { LABEL_COLORS, color, flag, label, rating } from "./marks";
import { Scrubber } from "./Scrubber";
import { bandPart, type Band } from "../org/stacks";

const POOL = 4096;
const PAD = 4;

interface Props {
  view: ViewData;
  /** True when `view` is a refetch of the same filter: keep the focused photo where it is on screen. */
  preserve: boolean;
  version: number;
  kind: LayoutKind;
  cellSize: number;
  focus: number;
  selection: Set<number>;
  thumbVer: (id: number) => number | undefined;
  onPointer: (index: number, e: React.MouseEvent) => void;
  onOpen: (index: number) => void;
  onLayout: (l: AnyLayout) => void;
  /** Unfolded stacks, framed by a band. */
  bands?: Band[];
  isMissing?: (id: number) => boolean;
  /** The "⧉ n" badge of a stack was clicked. */
  onStack?: (index: number) => void;
  onClick?: (index: number, e: React.MouseEvent) => void;
  onContext?: (index: number, e: React.MouseEvent) => void;
  onDragStart?: (index: number, e: React.DragEvent) => void;
}

const NO_BANDS: Band[] = [];
const PRESENT = () => false;

/** Last layout time, read by the offscreen bench. */
export const gridStats = { layoutMs: 0, kind: "" };
(window as unknown as { nrGrid: typeof gridStats }).nrGrid = gridStats;

/** Virtual grid with its own scroll position, so a million photos never hit browser height limits. */
export function Grid(props: Props) {
  const { view, preserve, version, kind, cellSize, focus, selection, thumbVer, onPointer, onOpen, onLayout } = props;
  const { bands = NO_BANDS, isMissing = PRESENT, onStack, onClick, onContext, onDragStart } = props;
  const box = useRef<HTMLDivElement>(null);
  const [size, setSize] = useState<{ w: number; h: number } | null>(null);
  const [offset, setOffset] = useState(0);
  const [fast, setFast] = useState(false);
  const anchor = useRef(0);
  const focusY = useRef(0);
  const shown = useRef<ViewData | null>(null);
  const fastTimer = useRef(0);

  useLayoutEffect(() => {
    const el = box.current!;
    const r = el.getBoundingClientRect();
    setSize({ w: r.width, h: r.height });
    const ro = new ResizeObserver(([e]) => setSize({ w: e.contentRect.width, h: e.contentRect.height }));
    ro.observe(el);
    return () => ro.disconnect();
  }, []);

  const w = Math.max(100, size?.w ?? 0);
  const h = size?.h ?? 0;
  const layout: AnyLayout | null = useMemo(() => {
    if (!size) return null;
    const t0 = performance.now();
    const l =
      kind === "justified"
        ? computeJustified(view.sections, view.aspect, w, Math.round(cellSize * 0.75), 36, PAD)
        : computeLayout(view.sections, w, cellSize, 36, 2 / 3, PAD);
    gridStats.layoutMs = performance.now() - t0;
    gridStats.kind = kind;
    return l;
  }, [view, w, cellSize, kind, size === null]);
  const maxOffset = Math.max(0, (layout?.total ?? 0) - h);
  const clamp = (y: number) => Math.min(maxOffset, Math.max(0, y));

  useEffect(() => {
    if (layout) onLayout(layout);
  }, [layout, onLayout]);

  useLayoutEffect(() => {
    if (!layout) return;
    if (!view.count) return setOffset(0);
    const f = Math.min(Math.max(0, focus), view.count - 1);
    if (shown.current === null) {
      const b = boxOf(layout, f);
      setOffset(clamp(b.top - (h - b.height) / 2));
    } else if (shown.current !== view) {
      setOffset(preserve ? clamp(boxOf(layout, f).top - focusY.current) : 0);
    } else {
      setOffset(clamp(anchorTop(layout, Math.min(anchor.current, view.count - 1))));
    }
    shown.current = view;
  }, [layout]);

  const moveTo = (y: number | ((old: number) => number)) => {
    setOffset((old) => {
      const next = clamp(typeof y === "number" ? y : y(old));
      if (Math.abs(next - old) > h * 0.75) {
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
      moveBy(e.deltaY * (e.deltaMode === 1 ? 40 : e.deltaMode === 2 ? h : 1));
    };
    el.addEventListener("wheel", onWheel, { passive: false });
    return () => el.removeEventListener("wheel", onWheel);
  });

  const lastFocus = useRef(focus);
  useEffect(() => {
    if (lastFocus.current === focus || !layout) return;
    lastFocus.current = focus;
    if (focus < 0 || focus >= view.count) return;
    const b = boxOf(layout, focus);
    const above = anchorTop(layout, focus);
    moveTo((old) => (b.top < old ? above : b.top + b.height > old + h ? b.top + b.height - h : old));
  }, [focus]);

  const overscan = layout ? (layout.kind === "justified" ? layout.target : layout.cellH) : 0;
  const items = layout ? itemsIn(layout, offset, h, overscan) : [];
  const firstCell = items.find((i) => i.kind === "cell" && i.top + i.height > offset);
  if (firstCell?.kind === "cell") anchor.current = firstCell.index;
  if (layout && shown.current === view && focus < view.count) focusY.current = boxOf(layout, focus).top - offset;
  void version;

  return (
    <div className="grid-wrap">
      <div className={`grid ${kind}`} ref={box} tabIndex={-1}>
        {items.map((it) => {
          const y = it.top - offset;
          if (it.kind === "header") {
            const sec = view.sections[it.section];
            return (
              <div key={`h${it.section}`} className="sec-head" style={{ transform: `translateY(${y}px)` }}>
                <span>{dayTitle(sec.label)}</span>
                <span className="sec-count">
                  · {sec.count.toLocaleString()} photo{sec.count === 1 ? "" : "s"}
                </span>
              </div>
            );
          }
          const id = view.ids[it.index];
          const info = view.info[it.index];
          const f = flag(info);
          const band = bands.length ? bandPart(bands, it.index) : null;
          const stack = view.stack ? view.stack[it.index] : 0;
          const missing = isMissing(id);
          const cls = ["cell", selection.has(it.index) && "sel", focus === it.index && "focus", f === "reject" && "rejected", missing && "missing", band && `band ${band}`];
          return (
            <div
              key={it.index % POOL}
              className={cls.filter(Boolean).join(" ")}
              style={{ transform: `translate(${it.left}px, ${y}px)`, width: it.width, height: it.height }}
              draggable={!!onDragStart}
              onDragStart={onDragStart && ((e) => onDragStart(it.index, e))}
              onMouseDown={(e) => e.button === 0 && onPointer(it.index, e)}
              onClick={onClick && ((e) => onClick(it.index, e))}
              onContextMenu={onContext && ((e) => onContext(it.index, e))}
              onDoubleClick={() => onOpen(it.index)}
            >
              <div className="frame" style={{ background: color(info) }}>
                {!fast && <img key={id} src={thumbUrl(id, thumbVer(id))} draggable={false} decoding="async" alt="" />}
                {missing && <span className="miss-badge" title="File missing">?</span>}
              </div>
              {stack > 1 && (band === null || band === "start" || band === "only") && (
                <button
                  className={`stack-badge${band ? " open" : ""}`}
                  title={band ? "Fold this stack (S)" : `Stack of ${stack}: unfold (S)`}
                  onMouseDown={(e) => e.stopPropagation()}
                  onClick={(e) => (e.stopPropagation(), onStack?.(it.index))}
                >
                  ⧉ {stack}
                </button>
              )}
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
      {layout ? <Scrubber layout={layout} offset={offset} height={h} onScrub={moveTo} /> : <div className="scrubber" />}
    </div>
  );
}
