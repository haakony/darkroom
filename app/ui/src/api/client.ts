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
}

export type Extra = "aspect" | "burst" | "stack";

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
  | { type: "xmp"; failed: number; reason: string };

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

export type HistoryKind = "marks" | "keywords" | "album";

/** Undo or redo the last change; `changed` is null when there is nothing to undo or redo. */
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
