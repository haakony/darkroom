import { useRef, useState } from "react";
import { addPoint, curvePath, hitPoint, isLinear, movePoint, removePoint } from "./curveMath";
import type { Point } from "./doc";
import { histogramPath } from "./histogram";
import { capture } from "./Stage";

const S = 232;

interface Props {
  points: Point[];
  /** Luminance-ish histogram (mean of R, G, B) behind the curve. */
  hist: number[] | null;
  onChange(points: Point[]): void;
  onReset(): void;
}

/** Tone curve: click to add a point, drag to move, double-click a point to remove it. */
export function Curve({ points, hist, onChange, onReset }: Props) {
  const svg = useRef<SVGSVGElement>(null);
  const drag = useRef<{ i: number; pts: Point[] } | null>(null);
  const [hover, setHover] = useState(-1);
  const at = (e: React.PointerEvent | React.MouseEvent): Point => {
    const r = svg.current!.getBoundingClientRect();
    return [(e.clientX - r.left) / r.width, 1 - (e.clientY - r.top) / r.height];
  };
  const radius = () => 9 / (svg.current?.getBoundingClientRect().width || S);

  const onDown = (e: React.PointerEvent) => {
    if (e.button !== 0) return;
    const [x, y] = at(e);
    let i = hitPoint(points, x, y, radius());
    let pts = points;
    if (i < 0) {
      const added = addPoint(points, x);
      if (added.index < 0) return;
      ({ points: pts, index: i } = added);
      onChange(pts);
    }
    drag.current = { i, pts };
    capture(svg.current!, e.pointerId);
  };
  const onMove = (e: React.PointerEvent) => {
    const [x, y] = at(e);
    const d = drag.current;
    if (!d) return setHover(hitPoint(points, x, y, radius()));
    d.pts = movePoint(d.pts, d.i, x, y);
    onChange(d.pts);
  };
  const onUp = () => (drag.current = null);
  const onDouble = (e: React.MouseEvent) => {
    const [x, y] = at(e);
    const i = hitPoint(points, x, y, radius());
    if (i > 0 && i < points.length - 1) onChange(removePoint(points, i));
  };
  const hmax = hist ? Math.max(1, ...hist.slice(1, -1)) : 1;
  return (
    <div className="dv-curve">
      <svg
        ref={svg}
        viewBox={`0 0 ${S} ${S}`}
        onPointerDown={onDown}
        onPointerMove={onMove}
        onPointerUp={onUp}
        onPointerCancel={onUp}
        onPointerLeave={() => !drag.current && setHover(-1)}
        onDoubleClick={onDouble}
      >
        {hist && <path d={histogramPath(hist, hmax, S, S)} className="dv-curve-hist" />}
        {[1, 2, 3].map((k) => (
          <g key={k} className="dv-grid">
            <line x1={(k * S) / 4} y1={0} x2={(k * S) / 4} y2={S} />
            <line x1={0} y1={(k * S) / 4} x2={S} y2={(k * S) / 4} />
          </g>
        ))}
        <line x1={0} y1={S} x2={S} y2={0} className="dv-diag" />
        <path d={curvePath(points, S)} className="dv-curve-line" />
        {points.map(([x, y], i) => (
          <circle key={i} cx={x * S} cy={(1 - y) * S} r={i === hover ? 6 : 4.5} className="dv-curve-pt" />
        ))}
      </svg>
      <div className="dv-curve-foot">
        <span className="dv-dim">{points.length} points · double-click a point to remove it</span>
        <button className="dv-link" disabled={isLinear(points)} onClick={onReset}>
          Linear
        </button>
      </div>
    </div>
  );
}
