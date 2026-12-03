import { Marker, type Map as MlMap } from "maplibre-gl";
import { thumbUrl, type Cluster } from "../api/client";
import { clusterKey, countLabel, diffMarkers, markerSize } from "./clusters";

interface Shown {
  marker: Marker;
  c: Cluster;
  el: HTMLElement;
}

/** Cluster markers as DOM elements (thumbnail plus count), kept in step with the core's
 * clusters by key so panning does not reload thumbnails that stay on screen. */
export class ClusterLayer {
  private shown = new Map<string, Shown>();
  private sel = new Set<number>();

  constructor(
    private map: MlMap,
    private onClick: (c: Cluster) => void,
  ) {}

  set(clusters: Cluster[]) {
    const { add, remove } = diffMarkers(this.shown.keys(), clusters);
    for (const k of remove) {
      this.shown.get(k)?.marker.remove();
      this.shown.delete(k);
    }
    for (const c of add) {
      const el = clusterElement(c);
      el.addEventListener("click", (e) => (e.stopPropagation(), this.onClick(c)));
      const marker = new Marker({ element: el, anchor: "center" }).setLngLat([c.lon, c.lat]).addTo(this.map);
      this.shown.set(clusterKey(c), { marker, c, el });
    }
    this.highlight(this.sel);
  }

  /** Outlines single-photo markers whose photo is selected. */
  highlight(ids: Set<number>) {
    this.sel = ids;
    for (const s of this.shown.values()) s.el.classList.toggle("sel", s.c.id !== undefined && ids.has(s.c.id));
  }

  /** Marker elements in the DOM, for checks. */
  get size() {
    return this.shown.size;
  }

  clear() {
    for (const s of this.shown.values()) s.marker.remove();
    this.shown.clear();
  }
}

function clusterElement(c: Cluster): HTMLElement {
  const size = markerSize(c.count);
  const el = document.createElement("div");
  el.className = c.count > 1 ? "mp-cluster" : "mp-cluster one";
  el.style.width = el.style.height = `${size}px`;
  el.title = c.count > 1 ? `${c.count.toLocaleString()} photos: click to show them in the library` : "Click to show this photo in the library";
  el.dataset.count = String(c.count);
  const img = document.createElement("img");
  img.src = thumbUrl(c.sample);
  img.alt = "";
  img.draggable = false;
  img.decoding = "async";
  el.append(img);
  if (c.count > 1) {
    const n = document.createElement("span");
    n.className = "mp-count";
    n.textContent = countLabel(c.count);
    el.append(n);
  }
  return el;
}

/** Small pins at the selected photos' own locations. */
export class PinLayer {
  private pins: Marker[] = [];
  constructor(private map: MlMap) {}

  set(points: { id: number; lat: number; lon: number }[]) {
    this.clear();
    for (const p of points) {
      const el = document.createElement("div");
      el.className = "mp-pin";
      el.title = `Photo ${p.id}`;
      this.pins.push(new Marker({ element: el, anchor: "bottom" }).setLngLat([p.lon, p.lat]).addTo(this.map));
    }
  }

  clear() {
    this.pins.forEach((m) => m.remove());
    this.pins = [];
  }
}
