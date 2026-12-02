import "maplibre-gl/dist/maplibre-gl.css";
import "./map.css";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { fetchClusters, fetchMapStyle, fetchPhoto, fetchView, type Cluster, type Clusters, type ViewData } from "../api/client";
import type { ViewerProps } from "../loupe";
import { coreZoom, extent, filterBox, Latest } from "./clusters";
import { ClusterLayer, PinLayer } from "./markers";
import { MapMessage, StyleEditor } from "./MapMessage";
import { Strip } from "./Strip";
import { useDrop } from "./useDrop";
import { hadCamera, useMap } from "./useMap";

const WORLD: [number, number, number, number] = [-180, -90, 180, 90];
/** Most selected photos whose own pins are drawn. */
const PIN_MAX = 100;

/** Map of the library's current filter: clusters, a strip of photos to drag onto it, and
 * a cluster click that narrows the library to the cluster's area. */
export default function MapView(p: ViewerProps) {
  const { view, spec, onSpec } = p;
  const filter = useMemo(() => spec?.filter ?? {}, [spec]);
  const fkey = JSON.stringify(filter);
  const box = useRef<HTMLDivElement>(null);
  const [style, setStyle] = useState<string | null>(null);
  const { map, problem, camera } = useMap(box, style);
  const [clusters, setClusters] = useState<Clusters | null>(null);
  const [tick, setTick] = useState(0);
  const [notice, setNotice] = useState("");
  const [unplaced, setUnplaced] = useState<ViewData | null>(null);
  const [showUnplaced, setShowUnplaced] = useState(false);
  const [uSel, setUSel] = useState<{ focus: number; sel: Set<number> }>({ focus: -1, sel: new Set() });
  const [editStyle, setEditStyle] = useState(false);
  const [fitFirst] = useState(() => !hadCamera());
  const layer = useRef<ClusterLayer | null>(null);
  const pins = useRef<PinLayer | null>(null);
  const latest = useRef(new Latest());
  const report = useCallback((e: unknown) => setNotice(String((e as Error)?.message ?? e)), []);
  const drop = useDrop(map, (n, where) => (setTick((t) => t + 1), setNotice(`Placed ${n} photo${n === 1 ? "" : "s"}${where ? ` near ${where}` : ""} · Ctrl+Z undoes`)), report);

  useEffect(() => void fetchMapStyle().then(setStyle, () => setStyle("")), []);
  useEffect(() => {
    if (!notice) return;
    const t = setTimeout(() => setNotice(""), 5000);
    return () => clearTimeout(t);
  }, [notice]);

  const onCluster = useCallback(
    (c: Cluster) => {
      onSpec?.({ ...spec!, filter: { ...filter, bbox: filterBox(c.bbox) } });
      map?.fitBounds([c.bbox[0], c.bbox[1], c.bbox[2], c.bbox[3]], { padding: 80, maxZoom: 15, duration: 400 });
    },
    [onSpec, spec, filter, map],
  );
  const clickRef = useRef(onCluster);
  clickRef.current = onCluster;

  useEffect(() => {
    if (!map) return;
    layer.current = new ClusterLayer(map, (c) => clickRef.current(c));
    pins.current = new PinLayer(map);
    if (fitFirst) {
      fetchClusters(filter, 0, WORLD).then((c) => {
        const b = extent(c.clusters);
        if (b) map.fitBounds([b[0], b[1], b[2], b[3]], { padding: 80, maxZoom: 11, duration: 0 });
      }, report);
    }
    return () => {
      layer.current?.clear();
      pins.current?.clear();
      layer.current = pins.current = null;
    };
  }, [map]);

  // Clusters for the filter and the visible box; the view object changes on every reload (undo too).
  useEffect(() => {
    if (!camera) return;
    latest.current.run((s) => fetchClusters(filter, coreZoom(camera.zoom), camera.box, s)).then((c) => c && setClusters(c), report);
  }, [camera, fkey, view, tick]);
  useEffect(() => layer.current?.set(clusters?.clusters ?? []), [clusters, map]);

  useEffect(() => {
    if (!showUnplaced) return setUnplaced(null);
    const ctl = new AbortController();
    const f = { ...filter, bbox: undefined, has_gps: false };
    fetchView({ filter: f, sort: spec?.sort ?? "time", desc: spec?.desc ?? true }, ctl.signal).then((v) => {
      setUnplaced(v);
      setUSel({ focus: -1, sel: new Set() });
    }, () => {});
    return () => ctl.abort();
  }, [showUnplaced, fkey, view, tick]);

  // Pins at the selected photos (or the focused one), and their single-photo markers outlined.
  const selIds = useMemo(() => {
    const idx = p.selection.size ? [...p.selection].slice(0, PIN_MAX) : view.count ? [Math.min(p.focus, view.count - 1)] : [];
    return idx.map((i) => view.ids[i]);
  }, [p.selection, p.focus, view]);
  useEffect(() => {
    layer.current?.highlight(new Set(selIds));
    let live = true;
    Promise.all(selIds.map((id) => fetchPhoto(id).catch(() => null))).then((infos) => {
      if (!live) return;
      const pts = infos.flatMap((i) => (i && i.gps_lat != null && i.gps_lon != null ? [{ id: i.id, lat: i.gps_lat, lon: i.gps_lon }] : []));
      pins.current?.set(pts);
    });
    return () => void (live = false);
  }, [selIds.join(","), map, tick, view]);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.target instanceof HTMLInputElement || e.ctrlKey || e.metaKey || e.altKey) return;
      if (e.key === "Escape") return p.onExit();
      const step = e.key === "ArrowRight" ? 1 : e.key === "ArrowLeft" ? -1 : 0;
      if (!step) return;
      e.preventDefault();
      if (unplaced) setUSel((s) => ({ focus: Math.max(0, Math.min(unplaced.count - 1, s.focus + step)), sel: new Set() }));
      else if (view.count) p.onFocus(Math.max(0, Math.min(view.count - 1, p.focus + step)));
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  });

  const strip = unplaced ?? view;
  const pick = (i: number, e: React.MouseEvent, focus: number, sel: Set<number>, set: (f: number, s: Set<number>) => void) => {
    const next = new Set(sel);
    if (e.shiftKey) for (let k = Math.min(focus < 0 ? i : focus, i); k <= Math.max(focus, i); k++) next.add(k);
    else if (e.ctrlKey || e.metaKey) {
      if (!next.size && focus >= 0 && focus !== i) next.add(focus);
      next.has(i) ? next.delete(i) : next.add(i);
    }
    else next.clear();
    set(i, next);
  };
  const stripProps = unplaced
    ? {
        focus: uSel.focus,
        selection: uSel.sel,
        onPick: (i: number, e: React.MouseEvent) => pick(i, e, uSel.focus, uSel.sel, (focus, sel) => setUSel({ focus, sel })),
        dragIds: (i: number) => (uSel.sel.has(i) ? [...uSel.sel].map((k) => unplaced.ids[k]) : [unplaced.ids[i]]),
      }
    : {
        focus: p.focus,
        selection: p.selection,
        onPick: (i: number, e: React.MouseEvent) => pick(i, e, p.focus, p.selection, (focus, sel) => (p.onSelection(sel), p.onFocus(focus))),
        dragIds: (i: number) => (p.selection.has(i) ? [...p.selection].map((k) => view.ids[k]) : [view.ids[i]]),
      };

  return (
    <div className="mp-root">
      <div className="mp-bar">
        {filter.bbox && (
          <button className="mp-chip" title="Show photos from everywhere again" onClick={() => onSpec?.({ ...spec!, filter: { ...filter, bbox: undefined } })}>
            Map area <span className="mp-x">×</span>
          </button>
        )}
        <span className="dim mp-counts">
          {clusters ? `${clusters.total.toLocaleString()} placed here · ${clusters.unplaced.toLocaleString()} without a location` : "Loading clusters…"}
        </span>
        <span className="spacer" />
        <button className={`mp-toggle${showUnplaced ? " on" : ""}`} title="Photos in this view without a location: drag them onto the map" onClick={() => setShowUnplaced((s) => !s)}>
          Unplaced{clusters ? ` (${clusters.unplaced.toLocaleString()})` : ""}
        </button>
        <button className="mp-toggle" title="Map style (map_style setting)" onClick={() => setEditStyle((s) => !s)}>
          Map style…
        </button>
      </div>
      {editStyle && style !== null && <StyleEditor style={style} onSaved={(s) => (setStyle(s), setEditStyle(false))} onClose={() => setEditStyle(false)} onError={report} />}
      <div className={`mp-map${drop.at ? " dropping" : ""}`} {...drop.handlers}>
        <div ref={box} className="mp-canvas" data-markers={clusters?.clusters.length ?? 0} />
        {problem && <MapMessage problem={problem} style={style ?? ""} />}
        {drop.at && (
          <div className="mp-drop" style={{ left: drop.at.x, top: drop.at.y }}>
            <div className="mp-drop-pin" />
            <div className="mp-drop-label">
              {drop.at.n} photo{drop.at.n === 1 ? "" : "s"} · {drop.place || "…"}
            </div>
          </div>
        )}
        {notice && <div className="mp-notice">{notice}</div>}
      </div>
      <Strip
        count={strip.count}
        id={(i) => strip.ids[i]}
        info={(i) => strip.info[i]}
        focus={stripProps.focus}
        selection={stripProps.selection}
        onPick={stripProps.onPick}
        onDragStart={(i, e) => drop.start(stripProps.dragIds(i), e)}
        empty={unplaced ? "Every photo in this view has a location." : "No photos in this view."}
      />
    </div>
  );
}
