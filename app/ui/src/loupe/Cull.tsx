import { useEffect, useMemo, useRef, useState } from "react";
import { previewUrl, type MarkChange } from "../api/client";
import { color, flag, rating } from "../library/marks";
import { burstHeader, burstStarts, cullPair, keepPickRejectRest, realBurstAt, realBursts, realNext, realPrev, realStep, referenceFrame, snapToBurst } from "./burst";
import { aspectOf, commonKey, InfoOverlay, useInfoMode, useLinkedZoom, usePhoto, usePrefetch, useViewerKeys } from "./common";
import { Filmstrip } from "./Filmstrip";
import { NO_ZOOM } from "./geometry";
import type { ViewerProps } from "./index";
import { Bar, Keys } from "./Loupe";
import { Pane, type PaneHandle } from "./Pane";

let lastAuto = true;

/** Burst-aware culling: the burst's pick (or first frame) beside the next candidate. */
export function Cull(p: ViewerProps) {
  const { view, version, focus } = p;
  const count = view.count;
  const rb = useMemo(() => realBursts(burstStarts(view.burst, count), count), [view]);
  const [auto, setAuto] = useState(lastAuto);
  const [mode, cycleInfo] = useInfoMode();
  const left = useRef<PaneHandle>(null);
  const right = useRef<PaneHandle>(null);
  const { zoom, setZoom, toggle } = useLinkedZoom([left, right]);
  usePrefetch(view, focus, previewUrl, [1, 2, -1]);

  const none = !rb.starts.length;
  const r = realBurstAt(rb, focus) ?? { k: 0, n: rb.starts.length, start: focus, end: Math.min(count, focus + 1) };
  useEffect(() => {
    const s = snapToBurst(rb, focus);
    if (count && !none && s !== focus) p.onFocus(s);
  }, [rb, focus]);
  const ref =referenceFrame(r, (i) => flag(view.info[i]) === "pick");
  const pair = cullPair(r, focus, ref);
  const first = usePhoto(count ? view.ids[r.start] : undefined, 0, 120);
  const last = usePhoto(count ? view.ids[r.end - 1] : undefined, 0, 120);
  const seconds = first?.capture_time != null && last?.capture_time != null ? Math.abs(last.capture_time - first.capture_time) : null;

  useEffect(() => setZoom(NO_ZOOM), [r.start]);

  const go = (i: number) => count && p.onFocus(Math.max(0, Math.min(count - 1, i)));
  const mark = (indices: number[], change: MarkChange) => {
    p.onMark(indices, change);
    if (auto) go(realNext(rb, focus));
  };
  useViewerKeys((e) => {
    if (none) return e.key === "Escape" ? (p.onExit(), true) : false;
    if (e.key === "Enter" && e.shiftKey) {
      for (const c of keepPickRejectRest(r, focus)) p.onMark(c.indices, c.change);
      if (auto) go(realStep(rb, focus, 1));
      return true;
    }
    if (e.key.toLowerCase() === "a" && !e.shiftKey) {
      setAuto((a) => (lastAuto = !a));
      return true;
    }
    if (e.key === "ArrowRight") return go(realNext(rb, focus)), true;
    if (e.key === "ArrowLeft") return go(realPrev(rb, focus)), true;
    if (e.key === "ArrowDown") return go(realStep(rb, focus, 1)), true;
    if (e.key === "ArrowUp") return go(realStep(rb, focus, -1)), true;
    return commonKey(e, view, focus, { ...p, onMark: mark, onInfo: cycleInfo, onSpace: toggle });
  });

  if (!count) return <div className="lp-viewer lp-empty">No photos in this view.</div>;
  if (none)
    return (
      <div className="lp-viewer lp-empty">
        <div className="lp-nobursts">
          <b>No bursts in this view.</b>
          <span>Cull mode visits bursts only: two or more frames from one folder taken at most 2 s apart, with the view sorted by capture time.</span>
          <span>
            <kbd>G</kbd> back to the grid · <kbd>E</kbd> loupe for single photos
          </span>
        </div>
      </div>
    );
  const frames = r.end - r.start;
  const status = (i: number) => {
    const f = flag(view.info[i]);
    const stars = rating(view.info[i]) ? ` · ${"★".repeat(rating(view.info[i]))}` : "";
    if (f === "pick") return `⚑ picked${stars}`;
    if (f === "reject") return `✕ rejected${stars}`;
    return (i === focus ? "candidate" : i === r.start ? "first frame" : "next") + stars;
  };
  const side = (i: number, pane: React.RefObject<PaneHandle | null>) => (
    <div className="lp-half">
      <Pane
        ref={pane}
        id={view.ids[i]}
        aspect={aspectOf(view, i)}
        color={color(view.info[i])}
        zoom={zoom}
        onZoom={setZoom}
        active={i === focus}
        onActivate={() => go(i)}
        dim={flag(view.info[i]) === "reject"}
      >
        {i === focus && <InfoOverlay view={view} index={i} mode={mode} version={version} />}
      </Pane>
      <div className={i === focus ? "lp-caption on" : "lp-caption"}>
        <b>Frame {i - r.start + 1}</b>
        <span>· {status(i)}</span>
      </div>
    </div>
  );
  return (
    <div className="lp-viewer">
      <div className="lp-cullhead">
        <b>{burstHeader(r, seconds)}</b>
        <span className="spacer" />
        <span className="lp-dimtext">
          Frame {focus - r.start + 1} of {frames} · photo {(focus + 1).toLocaleString("en")} of {count.toLocaleString("en")}
        </span>
      </div>
      <div className="lp-cullbody">
        <div className={frames > 1 ? "lp-stage two" : "lp-stage"}>
          {side(pair.left, left)}
          {pair.right !== null && side(pair.right, right)}
          {pair.right === null && frames > 1 && (
            <div className="lp-half lp-endnote">
              Last frame of this burst.
              <br />
              <kbd>↓</kbd> next burst
            </div>
          )}
        </div>
        <Filmstrip
          view={view}
          version={version}
          focus={focus}
          range={[r.start, r.end]}
          vertical
          numbered
          marked={pair.right === null ? [pair.left] : [pair.left, pair.right]}
          onPick={go}
        />
      </div>
      <Bar>
        <button className={auto ? "lp-toggle on" : "lp-toggle"} onClick={() => setAuto((a) => (lastAuto = !a))}>
          Auto-advance {auto ? "✓" : "off"}
        </button>
        <span className="spacer" />
        <Keys k="⇧Enter">keep pick, reject rest</Keys>
        <Keys k="←→">frame</Keys>
        <Keys k="↑↓">burst</Keys>
        <Keys k="A">auto-advance</Keys>
        <Keys k="Space">zoom</Keys>
        <Keys k="Esc">grid</Keys>
      </Bar>
    </div>
  );
}
