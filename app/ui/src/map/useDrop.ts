import type { Map as MlMap } from "maplibre-gl";
import { useEffect, useMemo, useRef, useState } from "react";
import { lookupPlace, placeName, placePhotos } from "../api/client";
import { debounce, Latest } from "./clusters";

/** Not App's "application/x-nr-photos": album drops read App's own drag list, not ours. */
export const DRAG_TYPE = "application/x-nr-map-photos";
const LOOKUP_MS = 120;

export interface DragAt {
  x: number;
  y: number;
  lat: number;
  lon: number;
  n: number;
}

/** Dragging photos from the strip onto the map: a pin under the pointer with the place
 * name the photos would get, and `POST /api/geo/place` on drop. */
export function useDrop(map: MlMap | null, onPlaced: (n: number, where: string) => void, onError: (e: unknown) => void) {
  const [at, setAt] = useState<DragAt | null>(null);
  const [place, setPlace] = useState("");
  const ids = useRef<number[]>([]);
  const latest = useRef(new Latest());
  const lookup = useMemo(
    () =>
      debounce((lat: number, lon: number) => {
        latest.current.run((s) => lookupPlace(lat, lon, s)).then(
          (p) => p !== undefined && setPlace(placeName(p) || "No town nearby"),
          () => setPlace(""),
        );
      }, LOOKUP_MS),
    [],
  );
  useEffect(() => () => (lookup.cancel(), latest.current.cancel()), [lookup]);

  const where = (e: React.DragEvent): DragAt | null => {
    if (!map) return null;
    const r = e.currentTarget.getBoundingClientRect();
    const x = e.clientX - r.left;
    const y = e.clientY - r.top;
    const ll = map.unproject([x, y]).wrap();
    return { x, y, lat: ll.lat, lon: ll.lng, n: ids.current.length };
  };
  const clear = () => {
    lookup.cancel();
    latest.current.cancel();
    setAt(null);
    setPlace("");
  };

  return {
    at,
    place,
    /** Called by the strip when a drag of `list` starts. */
    start: (list: number[], e: React.DragEvent) => {
      ids.current = list;
      e.dataTransfer.setData(DRAG_TYPE, String(list.length));
      e.dataTransfer.effectAllowed = "copy";
    },
    handlers: {
      onDragOver: (e: React.DragEvent) => {
        if (!e.dataTransfer.types.includes(DRAG_TYPE) || !ids.current.length) return;
        const w = where(e);
        if (!w) return;
        e.preventDefault();
        e.dataTransfer.dropEffect = "copy";
        setAt(w);
        lookup(w.lat, w.lon);
      },
      onDragLeave: (e: React.DragEvent) => {
        if (!e.currentTarget.contains(e.relatedTarget as Node | null)) clear();
      },
      onDrop: (e: React.DragEvent) => {
        const w = where(e);
        const list = ids.current;
        const name = place;
        clear();
        ids.current = [];
        if (!w || !list.length) return;
        e.preventDefault();
        placePhotos(list, w.lat, w.lon).then(
          () => onPlaced(list.length, name),
          onError,
        );
      },
    },
    end: () => ((ids.current = []), clear()),
  };
}
