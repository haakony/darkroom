import { useEffect, useMemo, useRef, useState } from "react";
import { color } from "../library/marks";
import { aspectOf, commonKey, InfoOverlay, MarkBadges, useInfoMode, useLinkedZoom, useViewerKeys } from "./common";
import { Filmstrip } from "./Filmstrip";
import type { ViewerProps } from "./index";
import { Bar, Keys } from "./Loupe";
import { Pane, type PaneHandle } from "./Pane";
import { compareStep, firstCandidate } from "./picks";

export const sortedSelection = (s: Set<number>) => [...s].sort((a, b) => a - b);

/** 2-up: the focus is the select, the candidate steps through the selection; zoom and pan are linked. */
export function Compare(p: ViewerProps) {
  const { view, version, focus } = p;
  const sorted = useMemo(() => sortedSelection(p.selection), [p.selection]);
  const [cand, setCand] = useState(() => firstCandidate(sorted, focus, view.count));
  const [active, setActive] = useState<"select" | "candidate">("select");
  const left = useRef<PaneHandle>(null);
  const right = useRef<PaneHandle>(null);
  const { zoom, setZoom, toggle } = useLinkedZoom([left, right]);
  const [mode, cycleInfo] = useInfoMode();

  useEffect(() => {
    if (cand === focus || cand >= view.count) setCand(firstCandidate(sorted, focus, view.count));
  }, [focus, view, sorted]);

  const current = active === "select" ? focus : cand;
  useViewerKeys((e) => {
    if (e.key === "ArrowRight") return setCand(compareStep(sorted, focus, cand, view.count, 1)), true;
    if (e.key === "ArrowLeft") return setCand(compareStep(sorted, focus, cand, view.count, -1)), true;
    if (e.key === "ArrowUp") {
      setCand(compareStep(sorted, cand, cand, view.count, 1));
      return p.onFocus(cand), true;
    }
    if (e.key === "ArrowDown") {
      setCand(focus);
      return p.onFocus(cand), true;
    }
    if (e.key === "Enter") return setActive((a) => (a === "select" ? "candidate" : "select")), true;
    return commonKey(e, view, current, { ...p, onInfo: cycleInfo, onSpace: toggle });
  });

  if (view.count < 2) return <div className="lp-viewer lp-empty">Compare needs two photos.</div>;
  const side = (i: number, which: "select" | "candidate", ref: React.RefObject<PaneHandle | null>) => (
    <div className="lp-half">
      <Pane
        ref={ref}
        id={view.ids[i]}
        aspect={aspectOf(view, i)}
        color={color(view.info[i])}
        zoom={zoom}
        onZoom={setZoom}
        active={active === which}
        onActivate={() => setActive(which)}
      >
        <InfoOverlay view={view} index={i} mode={mode} version={version} />
      </Pane>
      <div className={active === which ? "lp-caption on" : "lp-caption"}>
        <b>{which === "select" ? "Select" : "Candidate"}</b>
        {active === which && <span className="lp-tag">marks</span>}
        <MarkBadges info={view.info[i]} />
      </div>
    </div>
  );
  return (
    <div className="lp-viewer">
      <div className="lp-stage two">
        {side(focus, "select", left)}
        {side(cand, "candidate", right)}
      </div>
      <Filmstrip
        view={view}
        version={version}
        focus={focus}
        selection={p.selection}
        marked={[cand]}
        onPick={(i) => i !== focus && setCand(i)}
      />
      <Bar>
        <span>
          Select {(focus + 1).toLocaleString("en")} · Candidate {(cand + 1).toLocaleString("en")} of {view.count.toLocaleString("en")}
        </span>
        <span className="lp-zoom">{zoom.on ? "100% linked" : "Fit"}</span>
        <span className="spacer" />
        <Keys k="←→">candidate</Keys>
        <Keys k="↑">make select</Keys>
        <Keys k="↓">swap</Keys>
        <Keys k="Enter / click">marks side</Keys>
        <Keys k="Space">zoom</Keys>
        <Keys k="Esc">grid</Keys>
      </Bar>
    </div>
  );
}
