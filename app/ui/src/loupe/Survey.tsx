import { useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { previewUrl, thumbUrl } from "../api/client";
import { thumbVers } from "../library/useCoreEvents";
import { color, flag } from "../library/marks";
import { aspectOf, commonKey, InfoOverlay, MarkBadges, useInfoMode, useViewerKeys } from "./common";
import { sortedSelection } from "./Compare";
import { Filmstrip } from "./Filmstrip";
import { fitRect, surveyGrid } from "./geometry";
import type { ViewerProps } from "./index";
import { Bar, Keys } from "./Loupe";
import { SURVEY_MAX, surveyIndices } from "./picks";

const GAP = 10;

/** The selection (or focus and its neighbours) fitted to the screen; marks hit the outlined photo. */
export function Survey(p: ViewerProps) {
  const { view, version, focus } = p;
  const box = useRef<HTMLDivElement>(null);
  const [size, setSize] = useState({ w: 0, h: 0 });
  const [mode, cycleInfo] = useInfoMode();
  const sorted = useMemo(() => sortedSelection(p.selection), [p.selection]);
  const [anchor, setAnchor] = useState(focus);
  const items = useMemo(() => surveyIndices(sorted, anchor, view.count), [sorted, anchor, view]);
  const current = items.includes(focus) ? focus : items[0];
  useEffect(() => {
    if (!items.includes(focus)) setAnchor(focus);
  }, [focus, items]);

  useLayoutEffect(() => {
    const el = box.current!;
    const ro = new ResizeObserver(([e]) => setSize({ w: e.contentRect.width, h: e.contentRect.height }));
    ro.observe(el);
    return () => ro.disconnect();
  }, []);

  const aspects = items.map((i) => aspectOf(view, i));
  const g = surveyGrid(aspects, size.w, size.h, GAP);
  const at = items.indexOf(current);
  const move = (d: number) => {
    const next = items[at + d];
    if (next !== undefined) p.onFocus(next);
  };
  useViewerKeys((e) => {
    if (e.key === "ArrowRight") return move(1), true;
    if (e.key === "ArrowLeft") return move(-1), true;
    if (e.key === "ArrowDown") return move(g.cols), true;
    if (e.key === "ArrowUp") return move(-g.cols), true;
    if (e.key === " ") return true;
    return commonKey(e, view, current ?? 0, { ...p, onInfo: cycleInfo, onSpace: () => {} });
  });

  const remove = (i: number) => {
    const next = new Set(p.selection);
    next.delete(i);
    p.onSelection(next);
    if (i === focus && next.size) p.onFocus(items.find((j) => next.has(j)) ?? focus);
  };

  const rows = Math.ceil(items.length / g.cols);
  const top = (size.h - (rows * g.cellH + (rows + 1) * GAP)) / 2;
  return (
    <div className="lp-viewer">
      <div className="lp-stage lp-survey" ref={box}>
        {size.w > 0 &&
          items.map((i, k) => {
            const r = fitRect(g.cellW, g.cellH - 26, aspects[k]);
            const x = GAP + (k % g.cols) * (g.cellW + GAP);
            const y = top + GAP + Math.floor(k / g.cols) * (g.cellH + GAP);
            const big = r.w > 380 || r.h > 380;
            const cls = ["lp-scell", i === current && "focus", flag(view.info[i]) === "reject" && "rejected"];
            return (
              <div
                key={i}
                className={cls.filter(Boolean).join(" ")}
                style={{ left: x, top: y, width: g.cellW, height: g.cellH }}
                onMouseDown={() => p.onFocus(i)}
              >
                <div className="lp-sphoto" style={{ left: r.x, top: r.y, width: r.w, height: r.h, background: color(view.info[i]) }}>
                  <img src={thumbUrl(view.ids[i], thumbVers.get(view.ids[i]))} alt="" draggable={false} />
                  {big && <img className="on" src={previewUrl(view.ids[i], thumbVers.get(view.ids[i]))} alt="" draggable={false} />}
                  {i === current && <InfoOverlay view={view} index={i} mode={mode} version={version} />}
                </div>
                <div className="lp-scaption" style={{ top: r.y + r.h + 3 }}>
                  <MarkBadges info={view.info[i]} />
                  {p.selection.has(i) && (
                    <button className="lp-remove" title="Remove from selection" onMouseDown={(e) => (e.stopPropagation(), remove(i))}>
                      ✕
                    </button>
                  )}
                </div>
              </div>
            );
          })}
      </div>
      <Filmstrip view={view} version={version} focus={current ?? focus} selection={p.selection} onPick={p.onFocus} />
      <Bar>
        <span>
          Survey of {items.length}
          {sorted.length > SURVEY_MAX ? ` (of ${sorted.length.toLocaleString("en")} selected)` : sorted.length ? " selected" : " around the focus"}
        </span>
        <span className="spacer" />
        <Keys k="←→↑↓">move</Keys>
        <Keys k="I">info</Keys>
        <Keys k="0–5 P X U">mark</Keys>
        <Keys k="Esc">grid</Keys>
      </Bar>
    </div>
  );
}
