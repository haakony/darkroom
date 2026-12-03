export type Flag = "none" | "pick" | "reject";
export type SortKey = "time" | "added" | "name" | "rating" | "album";

export interface Filter {
  rating_min?: number;
  rating_max?: number;
  flags?: Flag[];
  labels?: number[];
  folder?: number;
  recursive?: boolean;
  /** Case-insensitive substring of file name, folder path, camera model or keyword. */
  text?: string;
  /** Keyword ids; each also matches the keywords below it. */
  keywords?: number[];
  keywords_mode?: "any" | "all";
  album?: number;
  /** Only stack tops and unstacked photos. */
  collapse_stacks?: boolean;
  missing?: boolean;
  /** Only located photos inside [west, south, east, north]; west > east crosses 180°. */
  bbox?: [number, number, number, number];
  /** Only photos with (true) or without (false) a location. */
  has_gps?: boolean;
  /** Capture time range, inclusive, in camera-local seconds (stored as if UTC). */
  time_min?: number;
  time_max?: number;
  /** Case-insensitive substring of the camera model. */
  camera?: string;
  /** Keyword ids none of which (nor a keyword below them) a photo may carry. */
  keywords_not?: number[];
  /** Only the members of this stack, top first; ignores `collapse_stacks`. */
  stack?: number;
  /** Photos passing at least one of these filters; an empty list matches nothing. */
  any?: Filter[];
  /** Photos showing this person or unnamed group (virtual copies follow their master). */
  person?: number;
}

export type Extra = "aspect" | "burst" | "stack" | "missing";

export interface ViewSpec {
  filter: Filter;
  sort: SortKey;
  desc: boolean;
  extras?: Extra[];
}

export interface Section {
  start: number;
  count: number;
  label: string;
}

export interface ViewData {
  count: number;
  sections: Section[];
  ids: Uint32Array;
  /** Average colour in the low 24 bits, packed marks (see marks.ts) in the top 8. */
  info: Uint32Array;
  /** Width / height x 1000, when requested. */
  aspect?: Uint32Array;
  /** View index of the first frame of each photo's burst, when requested. */
  burst?: Uint32Array;
  /** Photos in each photo's stack, 0 when unstacked. */
  stack?: Uint32Array;
  /** 1 where the photo's file is missing. */
  missing?: Uint32Array;
}

export interface Folder {
  id: number;
  parent: number | null;
  name: string;
  count: number;
  /** Root the folder belongs to, when the core reports it. */
  root?: number;
}

export interface Root {
  id: number;
  path: string;
  photos: number;
  /** The folder is reachable now; absent from cores that predate it. */
  online?: boolean;
}

/** A place name from the GeoNames cities table. */
export interface Place {
  city: string;
  admin1: string | null;
  country: string;
  /** ISO 3166-1 alpha-2. */
  cc: string;
}

/** A named person with a face on a photo. */
export interface PhotoPerson {
  id: number;
  name: string;
}

export interface PhotoInfo {
  id: number;
  path: string;
  file_name: string;
  format: string;
  width: number | null;
  height: number | null;
  capture_time: number | null;
  camera: string | null;
  lens: string | null;
  iso: number | null;
  aperture: number | null;
  /** Exposure time in seconds. */
  shutter: number | null;
  focal: number | null;
  gps_lat: number | null;
  gps_lon: number | null;
  place?: Place | null;
  rating: number;
  flag: Flag;
  label: number;
  thumb_ver: number;
  synthetic?: boolean;
  keywords?: { id: number; path: string }[];
  /** Manual albums holding the photo. */
  albums?: number[];
  stack?: { id: number; top: number; count: number } | null;
  missing?: boolean;
  xmp?: "none" | "read" | "written" | "failed";
  /** Named people on the photo; absent from cores without faces. */
  people?: PhotoPerson[];
}

export interface MarkChange {
  rating?: number;
  flag?: Flag;
  label?: number;
}

export async function ok(r: Response): Promise<Response> {
  if (!r.ok) throw new Error(`${r.status} ${await r.text()}`);
  return r;
}

export const json =(body: unknown) => ({
  method: "POST",
  headers: { "content-type": "application/json" },
  body: JSON.stringify(body),
});

export async function fetchView(spec: ViewSpec, signal?: AbortSignal): Promise<ViewData> {
  const buf = await (await ok(await fetch("/api/view", { ...json(spec), signal }))).arrayBuffer();
  return parseView(buf);
}

export function parseView(buf: ArrayBuffer): ViewData {
  const headLen = new DataView(buf).getUint32(0, true);
  const head = JSON.parse(new TextDecoder().decode(new Uint8Array(buf, 4, headLen)));
  const n: number = head.count;
  const off = 4 + headLen;
  const view: ViewData = {
    count: n,
    sections: head.sections,
    ids: new Uint32Array(buf, off, n),
    info: new Uint32Array(buf, off + n * 4, n).slice(),
  };
  (head.extras ?? []).forEach((e: Extra, i: number) => {
    view[e] = new Uint32Array(buf, off + (2 + i) * n * 4, n);
  });
  return view;
}

export const fetchFolders = async (): Promise<Folder[]> =>
  (await ok(await fetch("/api/folders"))).json();

/** Roots, or none when the core predates the roots endpoint. */
export async function fetchRoots(): Promise<Root[]> {
  const r = await fetch("/api/roots");
  return r.ok ? r.json() : [];
}

/** Adds a folder read-only; throws the core's plain message when it refuses. */
export async function addRoot(path: string): Promise<number> {
  const r = await fetch("/api/roots", json({ path }));
  if (!r.ok) throw new Error((await r.text()) || `${r.status}`);
  return (await r.json()).id;
}

export type JobPhase = "scan" | "metadata" | "thumbs" | "done";
export type CoreEvent =
  | { type: "job"; root: number; phase: JobPhase; done: number; total: number }
  | { type: "photos"; added: number; changed: number }
  | { type: "thumb"; id: number; ver: number }
  | { type: "xmp"; failed: number; reason: string }
  /** The faces pass grouped `assigned` faces; people lists and counts may have changed. */
  | { type: "people"; assigned: number };

/** Listens to `WS /api/events`, reconnecting with backoff; returns a function that stops it. */
export function connectEvents(on: (e: CoreEvent) => void): () => void {
  let ws: WebSocket | null = null;
  let stopped = false;
  let delay = 1000;
  let timer = 0;
  const retry = () => {
    if (stopped) return;
    timer = window.setTimeout(open, delay);
    delay = Math.min(delay * 2, 30_000);
  };
  function open() {
    try {
      ws = new WebSocket(`${location.protocol === "https:" ? "wss" : "ws"}://${location.host}/api/events`);
    } catch {
      return retry();
    }
    ws.onopen = () => (delay = 1000);
    ws.onmessage = (m) => {
      try {
        on(JSON.parse(m.data));
      } catch {
        /* ignore malformed messages */
      }
    };
    ws.onclose = retry;
  }
  open();
  return () => {
    stopped = true;
    clearTimeout(timer);
    if (ws) ws.onclose = null;
    ws?.close();
  };
}

export const fetchPhoto = async (id: number): Promise<PhotoInfo> =>
  (await ok(await fetch(`/api/photos/${id}`))).json();

/** [photo id, packed marks] pairs the core reports after a change. */
export type Changed = [number, number][];

export async function postMarks(ids: number[], change: MarkChange): Promise<Changed> {
  return (await (await ok(await fetch("/api/marks", json({ ids, change })))).json()).changed;
}

export type HistoryKind = "marks" | "keywords" | "album" | "gps" | "edit" | "people";

/** Undo or redo the last change; `changed` is null when there is nothing to undo or redo. People
 * changes report `{person, people, photos}` rather than a list. */
export async function postHistory(which: "undo" | "redo"): Promise<{ kind: HistoryKind | null; changed: unknown[] | null }> {
  const r = await (await ok(await fetch(`/api/${which}`, { method: "POST" }))).json();
  return { kind: r.kind ?? (r.changed ? "marks" : null), changed: r.changed };
}

const v = (ver?: number) => (ver ? `?v=${ver}` : "");
export const thumbUrl = (id: number, ver?: number) => `/api/thumbs/${id}${v(ver)}`;
export const previewUrl = (id: number, ver?: number) => `/api/previews/${id}${v(ver)}`;
export const fullUrl = (id: number, ver?: number) => `/api/full/${id}${v(ver)}`;

declare global {
  interface Window {
    /** Electron preload bridge; absent in a plain browser. */
    nr?: { pickFolders(): Promise<string[]>; pickFile?(): Promise<string | null>; reveal(path: string): Promise<void> };
  }
}

/** One map cluster: its centre, size, the photo when it holds one, a sample photo and extent. */
export interface Cluster {
  lat: number;
  lon: number;
  count: number;
  id?: number;
  sample: number;
  /** West, south, east, north. */
  bbox: [number, number, number, number];
}

export interface Clusters {
  z: number;
  /** Located photos in the box passing the filter. */
  total: number;
  /** Photos passing the filter that have no location. */
  unplaced: number;
  clusters: Cluster[];
}

/** Clusters of the filter's located photos at zoom `z` (256 px tiles) inside `bbox`. */
export async function fetchClusters(filter: Filter, z: number, bbox: [number, number, number, number], signal?: AbortSignal): Promise<Clusters> {
  return (await ok(await fetch("/api/geo/clusters", { ...json({ filter, z, bbox }), signal }))).json();
}

/** Moves photos to a place (undoable); null lat and lon remove their location. */
export async function placePhotos(ids: number[], lat: number | null, lon: number | null): Promise<unknown[]> {
  return (await (await ok(await fetch("/api/geo/place", json({ ids, lat, lon })))).json()).changed;
}

/** The place name a photo dropped at lat, lon would get, or null. */
export async function lookupPlace(lat: number, lon: number, signal?: AbortSignal): Promise<Place | null> {
  return (await ok(await fetch(`/api/geo/lookup?lat=${lat.toFixed(5)}&lon=${lon.toFixed(5)}`, { signal }))).json();
}

export const placeName = (p: Place | null | undefined) => (p ? [p.city, p.admin1, p.country].filter(Boolean).join(", ") : "");

/** Default MapLibre style when the core predates the `map_style` setting. */
export const DEFAULT_MAP_STYLE = "https://tiles.openfreemap.org/styles/liberty";

/** The `map_style` catalog setting (`GET /api/settings`). */
export async function fetchMapStyle(): Promise<string> {
  const r = await fetch("/api/settings");
  return (r.ok && (await r.json()).map_style) || DEFAULT_MAP_STYLE;
}

/** Saves `map_style`; blank restores the default. Returns the style now in force. */
export async function saveMapStyle(style: string): Promise<string> {
  const r = await ok(await fetch("/api/settings", { ...json({ map_style: style }), method: "PUT" }));
  return (await r.json()).map_style ?? DEFAULT_MAP_STYLE;
}

/** `{"type":"job","kind":"import"}` progress of a Lightroom catalog import. */
export interface ImportEvent {
  type: "job";
  kind: "import";
  job: number;
  phase: ImportPhase;
  state: ImportState;
  done: number;
  total: number;
  dry_run: boolean;
}
export type ImportPhase = "read" | "roots" | "index" | "apply" | "done";
export type ImportState = "running" | "done" | "failed";

export interface ImportJob {
  job: number;
  path: string;
  dry_run: boolean;
  state: ImportState;
  phase: ImportPhase;
  done: number;
  total: number;
  error: string | null;
  summary: ImportSummary | null;
}

/** What an import did, or with `dry_run` would do (`crates/nr-lrcat/src/summary.rs`). */
export interface ImportSummary {
  dry_run: boolean;
  catalog: string;
  version: string;
  roots: { lr_path: string; path: string; on_disk: boolean; id: number | null; status: "reused" | "added" | "new" | "unused" }[];
  files: {
    images: number;
    masters: number;
    matched: number;
    elsewhere: number;
    copies: number;
    to_index: number;
    missing: number;
    left_out: number;
    skipped: number;
    unsupported: number;
    not_indexed: number;
    unmapped: { path: string; reason: string }[];
  };
  folders: ImportFolder[];
  marks: { rated: number; picked: number; rejected: number; labelled: number; changed: number };
  unknown_labels: { text: string; count: number }[];
  keywords: { lr: number; created: number; existing: number; photos: number };
  albums: { sets: number; manual: number; smart: number; created: number; reused: number; photos_added: number };
  smart_skipped: { name: string; reason: string }[];
  stacks: { lr: number; created: number; kept: number; skipped: number; collapsed: number };
  virtual_copies: { count: number; names: string[]; in_collections: number; imported: boolean };
  other_collections: string[];
}

/** Where one Lightroom folder's images were found (`crates/nr-lrcat/src/folders.rs`). */
export interface ImportFolder {
  lr: string;
  images: number;
  found: number;
  rated: number;
  to: string | null;
  to_count: number;
  sample: number[];
  how: "auto" | "chosen" | "skipped";
}

/** Lightroom folder to a folder here, or null to skip it. */
export type FolderChoices = Record<string, string | null>;

/** A Lightroom catalog kept in the Lightroom window (`crates/nr-server/src/lrcat_saved.rs`). */
export interface SavedCatalog {
  path: string;
  modified: number;
  images: number;
  rated: number;
  picked: number;
  labelled: number;
  imported: number | null;
  changed: number | null;
  exists: boolean;
}

const catalogs = async (method: string, body?: object): Promise<SavedCatalog[]> => {
  const r = await fetch("/api/import/catalogs", body ? { ...json(body), method } : { method });
  if (!r.ok) throw new Error((await r.text()) || `${r.status}`);
  return r.json();
};
export const listCatalogs = () => catalogs("GET");
export const addCatalog = (path: string) => catalogs("POST", { path });
export const removeCatalog = (path: string) => catalogs("DELETE", { path });

/** Starts a Lightroom catalog import; throws the core's plain message when it refuses the file. */
export async function startImport(path: string, dryRun: boolean, keepMissing = true, choices: FolderChoices = {}): Promise<number> {
  const r = await fetch("/api/import/lrcat", json({ path, dry_run: dryRun, keep_missing: keepMissing, choices }));
  if (!r.ok) throw new Error((await r.text()) || `${r.status}`);
  return (await r.json()).job;
}

export const fetchImport = async (job: number): Promise<ImportJob> => (await ok(await fetch(`/api/import/lrcat/${job}`))).json();
