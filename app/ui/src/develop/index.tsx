import { useEffect, useMemo, useRef, useState } from "react";
import { previewUrl } from "../api/client";
import { changeForKey } from "../library/marks";
import { aspectOf, useViewerKeys } from "../loupe/common";
import type { ViewerProps } from "../loupe";
import { Bar, Keys } from "../loupe/Loupe";
import { onDevEvent, render, type Rendered } from "./api";
import { cropResult, CropTool, openCrop, type CropState } from "./CropTool";
import { renderDoc, resetAt, setAt, type EditDoc } from "./doc";
import { LutPanel } from "./LutPanel";
import { LutStrip } from "./LutStrip";
import { Basic, Detail, Histogram, Hsl, ToneCurve, type PanelActions } from "./Panel";
import { LatestQueue } from "./queue";
import { History, Presets } from "./Side";
import { Stage, type Shown } from "./Stage";
import { Strip } from "./Strip";
import { useActions } from "./useActions";
import { useEdit } from "./useEdit";
import "./develop.css";

interface Req {
  id: number;
  doc: EditDoc;
  edge: number;
  before: boolean;
  inputAt?: number;
}
type View = Shown & { w: number; h: number; hist: number[][] | null; full: boolean; before: boolean };

/** Develop: photo, LUT previews and filmstrip; presets and history left, adjustments right. */
export function Develop(p: ViewerProps) {
  const { view, version, focus, selection } = p;
  const id = view.count ? view.ids[Math.min(focus, view.count - 1)] : undefined;
  const A = view.count ? aspectOf(view, focus) : 1.5;
  const [notice, setNotice] = useState("");
  const [vers, setVers] = useState(() => new Map<number, number>());
  const bumpVer = (pid: number, ver: number) => setVers((m) => (m.get(pid) === ver ? m : new Map(m).set(pid, ver)));
  const onError = (e: unknown) => setNotice(String((e as Error)?.message ?? e).replace(/^\d+ /, ""));
  const edit = useEdit(id, version, onError, (pid, r) => bumpVer(pid, r.thumb_ver));
  const doc = edit.doc;
  const [before, setBefore] = useState(false);
  const [crop, setCrop] = useState<CropState | null>(null);
  const [edge, setEdge] = useState(0);
  const [shown, setShown] = useState<View | null>(null);
  const inputAt = useRef(0);
  const act = useActions({ p, id, doc, edit, setNotice });

  useEffect(() => {
    if (!notice) return;
    const t = setTimeout(() => setNotice(""), 4000);
    return () => clearTimeout(t);
  }, [notice]);

  const idRef = useRef(id);
  idRef.current = id;
  useEffect(
    () =>
      onDevEvent((e) => {
        if (e.type !== "thumb" || !("id" in e)) return;
        bumpVer(e.id, e.ver);
        if (e.id === idRef.current) edit.refresh();
      }),
    [],
  );

  const queue = useMemo(() => {
    let latest = 0;
    return new LatestQueue<Req & { seq: number }, Rendered>(
      (r) => render(r.id, r.doc, r.edge, r.before),
      (r, res) => {
        const im = new Image();
        im.src = res.url;
        im.decode().catch(() => {}).then(() => {
          if (r.seq < latest) return URL.revokeObjectURL(res.url);
          latest = r.seq;
          setShown((old) => {
            if (old) setTimeout(() => URL.revokeObjectURL(old.url), 2000);
            return { id: r.id, url: res.url, inputAt: r.inputAt, w: res.w, h: res.h, hist: res.hist, full: !r.doc.crop, before: r.before };
          });
        });
      },
      (_r, e) => onError(e),
    );
  }, []);
  const seq = useRef(0);
  const push = (r: Req) => queue.push(String(r.id), { ...r, seq: ++seq.current });

  useEffect(() => {
    if (!doc || id === undefined || !edge) return;
    push({ id, doc: renderDoc(doc, !!crop), edge, before, inputAt: inputAt.current || undefined });
    inputAt.current = 0;
  }, [doc, id, edge, before, !!crop]);
  useEffect(() => () => queue.cancel(String(id)), [id]);
  useEffect(() => setCrop(null), [id]);
  const shownUrl = useRef("");
  shownUrl.current = shown?.url ?? "";
  useEffect(() => () => URL.revokeObjectURL(shownUrl.current), []);

  const set = (next: EditDoc, label?: string) => {
    inputAt.current = performance.now();
    edit.setDoc(next, label);
  };
  const go = (i: number) => view.count && p.onFocus(Math.max(0, Math.min(view.count - 1, i)));
  const applyCrop = () => {
    if (crop && doc) set({ ...doc, crop: cropResult(crop.value) }, "Crop");
    setCrop(null);
  };
  const toggleCrop = () => (crop ? applyCrop() : doc && (setBefore(false), setCrop(openCrop(doc.crop, A))));

  useViewerKeys((e) => {
    if (e.key === "ArrowRight" || e.key === "ArrowDown") return go(focus + 1), true;
    if (e.key === "ArrowLeft" || e.key === "ArrowUp") return go(focus - 1), true;
    if (e.key === "Home") return go(0), true;
    if (e.key === "End") return go(view.count - 1), true;
    if (e.key === "\\") return !crop && setBefore((b) => !b), true;
    if (e.key.toLowerCase() === "r" && !e.shiftKey) return toggleCrop(), true;
    if (crop && e.key === "Enter") return applyCrop(), true;
    if (e.key === "Escape") return crop ? setCrop(null) : p.onExit(), true;
    if (!view.count || e.shiftKey || id === undefined) return false;
    const change = changeForKey(e.key, view.info[focus]);
    if (change) p.onMark([focus], change);
    return !!change;
  });

  if (!view.count || id === undefined) return <div className="lp-viewer lp-empty">No photos in this view.</div>;
  const mine = shown?.id === id ? shown : null;
  const cropView = !!crop && !!mine?.full && !mine.before;
  const target = before || crop ? A : doc?.crop ? (A * doc.crop.w) / doc.crop.h : A;
  const panel: PanelActions | null = doc && {
    doc,
    set: (path, v) => set(setAt(doc, path, v)),
    reset: (path) => set(resetAt(doc, path), "Reset slider"),
    setCurve: (points) => set({ ...doc, curve: points }),
  };
  const synced = [...selection].filter((i) => i !== focus).length;

  return (
    <div className="lp-viewer dv-root">
      <div className="dv-main">
        <aside className="dv-left">
          <div className="dv-scroll">
            <Presets presets={act.presets} onApply={act.applyPreset} onSave={act.savePreset} onRename={act.renamePreset} onDelete={act.deletePreset} />
            <History history={edit.history} onRestore={(n) => (n ? edit.restore(n) : act.reset())} />
          </div>
          <div className="dv-buttons">
            <button onClick={act.copy} title="Ctrl+Shift+C">Copy</button>
            <button onClick={act.paste} disabled={!act.clip} title="Ctrl+Shift+V">Paste</button>
          </div>
        </aside>
        <div className="dv-center">
          <Stage
            id={id}
            aspect={A}
            target={target}
            image={mine}
            placeholder={previewUrl(id, vers.get(id))}
            onEdge={setEdge}
            crop={cropView && crop ? { value: crop.value, ratio: crop.ratio, onChange: (c) => setCrop({ ...crop, value: c, base: c }) } : undefined}
          >
            {before && <div className="dv-badge">Before</div>}
            {!doc && <div className="dv-badge dim">Loading…</div>}
          </Stage>
          {doc && <LutStrip id={id} doc={doc} luts={act.luts} busy={() => queue.busy()} onPick={(lut, label) => set({ ...doc, lut }, label)} />}
        </div>
        <aside className="dv-right">
          <Histogram hist={mine?.hist ?? null} label={mine ? `${mine.w} × ${mine.h}${mine.before ? " · before" : ""}` : ""} />
          {crop && <CropTool state={crop} aspect={A} onState={setCrop} onDone={applyCrop} onCancel={() => setCrop(null)} />}
          {panel && (
            <div className="dv-scroll">
              <Basic {...panel} />
              <ToneCurve {...panel} hist={mine?.hist ?? null} />
              <Hsl {...panel} />
              <Detail {...panel} />
              <LutPanel
                doc={panel.doc}
                luts={act.luts}
                setLut={(lut, label) => set({ ...panel.doc, lut }, label)}
                setStrength={(s) => panel.doc.lut && set({ ...panel.doc, lut: { ...panel.doc.lut, strength: s } })}
                onImport={act.importLut}
                onDelete={act.deleteLut}
              />
            </div>
          )}
          <div className="dv-buttons">
            <button onClick={() => act.sync(synced)} disabled={!synced} title="Apply these settings (not the crop) to the other selected photos">
              Sync{synced ? ` (${synced})` : ""}
            </button>
            <button onClick={act.reset}>Reset</button>
          </div>
        </aside>
      </div>
      <Strip view={view} version={version} focus={focus} selection={selection} vers={vers} onPick={act.pick} />
      <Bar>
        <span>{(focus + 1).toLocaleString("en")} / {view.count.toLocaleString("en")}</span>
        <button className={`lp-toggle${before ? " on" : ""}`} onClick={() => !crop && setBefore((b) => !b)}>Before</button>
        <button className={`lp-toggle${crop ? " on" : ""}`} onClick={toggleCrop}>Crop</button>
        <button className="lp-toggle" onClick={act.virtualCopy} title="Ctrl+'">Virtual copy</button>
        {notice && <span className="dv-notice">{notice}</span>}
        <span className="spacer" />
        <Keys k="\">before</Keys>
        <Keys k="R">crop</Keys>
        <Keys k="Ctrl+⇧C/V">copy/paste</Keys>
        <Keys k="Esc">grid</Keys>
      </Bar>
    </div>
  );
}
