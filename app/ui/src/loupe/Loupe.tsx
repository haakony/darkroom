import { useRef } from "react";
import { previewUrl } from "../api/client";
import { color } from "../library/marks";
import { aspectOf, commonKey, InfoOverlay, useInfoMode, useLinkedZoom, usePrefetch, useViewerKeys } from "./common";
import { Filmstrip } from "./Filmstrip";
import type { ViewerProps } from "./index";
import { Pane, type PaneHandle } from "./Pane";

export function Bar({ children }: { children: React.ReactNode }) {
  return <div className="lp-bar">{children}</div>;
}

export function Keys({ k, children }: { k: string; children: React.ReactNode }) {
  return (
    <span className="lp-hint">
      <kbd>{k}</kbd> {children}
    </span>
  );
}

/** One photo large with the filmstrip below. */
export function Loupe(p: ViewerProps) {
  const { view, version, focus } = p;
  const pane = useRef<PaneHandle>(null);
  const { zoom, setZoom, toggle } = useLinkedZoom([pane]);
  const [mode, cycleInfo] = useInfoMode();
  usePrefetch(view, focus, previewUrl);

  const go = (i: number) => view.count && p.onFocus(Math.max(0, Math.min(view.count - 1, i)));
  useViewerKeys((e) => {
    if (e.key === "ArrowRight" || e.key === "ArrowDown") return go(focus + 1), true;
    if (e.key === "ArrowLeft" || e.key === "ArrowUp") return go(focus - 1), true;
    if (e.key === "Home") return go(0), true;
    if (e.key === "End") return go(view.count - 1), true;
    return commonKey(e, view, focus, { ...p, onInfo: cycleInfo, onSpace: toggle });
  });

  if (!view.count) return <div className="lp-viewer lp-empty">No photos in this view.</div>;
  return (
    <div className="lp-viewer">
      <div className="lp-stage">
        <Pane ref={pane} id={view.ids[focus]} aspect={aspectOf(view, focus)} color={color(view.info[focus])} zoom={zoom} onZoom={setZoom}>
          <InfoOverlay view={view} index={focus} mode={mode} version={version} />
        </Pane>
      </div>
      <Filmstrip view={view} version={version} focus={focus} selection={p.selection} onPick={go} />
      <Bar>
        <span>{(focus + 1).toLocaleString("en")} / {view.count.toLocaleString("en")}</span>
        <span className="lp-zoom">{zoom.on ? "100%" : "Fit"}</span>
        <span className="spacer" />
        <Keys k="←→">step</Keys>
        <Keys k="Space">zoom</Keys>
        <Keys k="I">info</Keys>
        <Keys k="F">faces</Keys>
        <Keys k="0–5 P X U">mark</Keys>
        <Keys k="Esc">grid</Keys>
      </Bar>
    </div>
  );
}
