import { Map as MlMap, NavigationControl, setWorkerUrl } from "maplibre-gl";
import workerUrl from "maplibre-gl/dist/maplibre-gl-worker.mjs?url";
import { useEffect, useState, type RefObject } from "react";
import { boundsBox, debounce, type Box } from "./clusters";

setWorkerUrl(workerUrl);

/** Why the map background is not drawn: no WebGL, the style or its tiles did not load. */
export type MapProblem = "webgl" | "style" | "tiles" | null;
export interface Camera {
  box: Box;
  zoom: number;
}

/** Credits beside the style's own (OpenFreeMap's names OpenFreeMap and OpenMapTiles). */
export const ATTRIBUTION = ["© OpenStreetMap contributors", "Place names: GeoNames (geonames.org), CC BY 4.0"];
/** Tile errors in a row before the map says tiles are not loading. */
const TILE_ERRORS = 3;
const MOVE_MS = 200;

/** Where the map was when the view closed, so coming back keeps it. */
let lastCamera: { center: [number, number]; zoom: number } | null = null;
export const hadCamera = () => lastCamera !== null;

/** A MapLibre map in `el` with `style`; reports its camera (debounced) and load problems. */
export function useMap(el: RefObject<HTMLDivElement | null>, style: string | null) {
  const [map, setMap] = useState<MlMap | null>(null);
  const [problem, setProblem] = useState<MapProblem>(null);
  const [camera, setCamera] = useState<Camera | null>(null);

  useEffect(() => {
    if (!style || !el.current) return;
    let m: MlMap;
    try {
      m = new MlMap({
        container: el.current,
        style,
        center: lastCamera?.center ?? [10, 50],
        zoom: lastCamera?.zoom ?? 1.5,
        attributionControl: { compact: false, customAttribution: ATTRIBUTION },
        keyboard: false,
        dragRotate: false,
        pitchWithRotate: false,
        touchPitch: false,
      });
    } catch {
      setProblem("webgl");
      return;
    }
    m.addControl(new NavigationControl({ showCompass: false }), "top-right");
    let loaded = false;
    let tileErrors = 0;
    const report = () => {
      const b = m.getBounds();
      const c = m.getCenter();
      lastCamera = { center: [c.lng, c.lat], zoom: m.getZoom() };
      setCamera({ box: boundsBox(b.getWest(), b.getSouth(), b.getEast(), b.getNorth()), zoom: m.getZoom() });
    };
    const moved = debounce(report, MOVE_MS);
    m.on("move", moved);
    m.on("moveend", () => moved.flush());
    m.on("load", () => ((loaded = true), setProblem((p) => (p === "style" ? null : p))));
    m.on("error", (e) => {
      const msg = String(e.error?.message ?? e.error ?? "");
      if (/webgl/i.test(msg)) return setProblem("webgl");
      if (!loaded && !m.isStyleLoaded()) return setProblem("style");
      if (++tileErrors >= TILE_ERRORS) setProblem("tiles");
    });
    m.on("data", (e) => {
      if (e.dataType === "source" && "tile" in e && e.tile) {
        tileErrors = 0;
        setProblem((p) => (p === "tiles" ? null : p));
      }
    });
    setMap(m);
    setProblem(null);
    report();
    return () => {
      moved.cancel();
      setMap(null);
      m.remove();
    };
  }, [style]);

  return { map, problem, camera };
}
