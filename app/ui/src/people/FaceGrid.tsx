import { useLayoutEffect, useRef, useState } from "react";
import type { Face } from "./api";
import { FACES_MIME, gridWindow } from "./model";
import { FaceImg } from "./parts";

const CELL = 124;

interface Props {
  faces: Face[];
  selected: Set<number>;
  onClick: (face: Face, e: React.MouseEvent) => void;
  /** Faces a drag from `face` carries. */
  onDragStart: (face: Face) => number[];
  onOpen: (face: Face) => void;
}

/** A person's faces as square crops, only the rows on screen rendered (groups can be huge). */
export function FaceGrid(p: Props) {
  const box = useRef<HTMLDivElement>(null);
  const [size, setSize] = useState({ w: 0, h: 0 });
  const [top, setTop] = useState(0);
  useLayoutEffect(() => {
    const ro = new ResizeObserver(([e]) => setSize({ w: e.contentRect.width, h: e.contentRect.height }));
    ro.observe(box.current!);
    return () => ro.disconnect();
  }, []);
  const cols = Math.max(1, Math.floor(size.w / CELL));
  const cell = size.w ? size.w / cols : CELL;
  const win = gridWindow(top, size.h, cell, cols, p.faces.length);
  const cells = [];
  for (let i = win.first; i < win.last; i++) {
    const f = p.faces[i];
    const sel = p.selected.has(f.id);
    cells.push(
      <div
        key={f.id}
        className={`pp-face${sel ? " sel" : ""}`}
        style={{ transform: `translate(${(i % cols) * cell}px, ${Math.floor(i / cols) * cell}px)`, width: cell, height: cell }}
        title={f.state === "auto" ? "Grouped automatically; not confirmed yet. Double-click to see the photo." : "Double-click to see the photo"}
        draggable
        onClick={(e) => p.onClick(f, e)}
        onDoubleClick={() => p.onOpen(f)}
        onDragStart={(e) => {
          const ids = p.onDragStart(f);
          e.dataTransfer.setData(FACES_MIME, JSON.stringify(ids));
          e.dataTransfer.effectAllowed = "move";
          if (ids.length > 1) setDragBadge(e, ids.length);
        }}
      >
        <FaceImg id={f.id} />
        {f.state === "auto" && <span className="pp-auto">?</span>}
      </div>,
    );
  }
  return (
    <div ref={box} className="pp-grid" onScroll={(e) => setTop(e.currentTarget.scrollTop)}>
      <div style={{ height: win.rows * cell, position: "relative" }}>{cells}</div>
    </div>
  );
}

/** Drag image showing how many faces move. */
function setDragBadge(e: React.DragEvent, n: number) {
  const el = document.createElement("div");
  el.className = "pp-dragbadge";
  el.textContent = `${n} faces`;
  document.body.appendChild(el);
  e.dataTransfer.setDragImage(el, 10, 10);
  setTimeout(() => el.remove(), 0);
}
