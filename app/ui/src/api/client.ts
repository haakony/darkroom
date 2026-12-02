export type Flag = "none" | "pick" | "reject";
export type SortKey = "time" | "added" | "name" | "rating";

export interface Filter {
  rating_min?: number;
  rating_max?: number;
  flags?: Flag[];
  labels?: number[];
  folder?: number;
  recursive?: boolean;
}

export interface ViewSpec {
  filter: Filter;
  sort: SortKey;
  desc: boolean;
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
}

export interface Folder {
  id: number;
  parent: number | null;
  name: string;
  count: number;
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
  rating: number;
  flag: Flag;
  label: number;
  thumb_ver: number;
}

export interface MarkChange {
  rating?: number;
  flag?: Flag;
  label?: number;
}

async function ok(r: Response): Promise<Response> {
  if (!r.ok) throw new Error(`${r.status} ${await r.text()}`);
  return r;
}

const json = (body: unknown) => ({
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
  return {
    count: n,
    sections: head.sections,
    ids: new Uint32Array(buf, off, n),
    info: new Uint32Array(buf, off + n * 4, n).slice(),
  };
}

export const fetchFolders = async (): Promise<Folder[]> =>
  (await ok(await fetch("/api/folders"))).json();

export const fetchPhoto = async (id: number): Promise<PhotoInfo> =>
  (await ok(await fetch(`/api/photos/${id}`))).json();

export async function postMarks(ids: number[], change: MarkChange): Promise<void> {
  await ok(await fetch("/api/marks", json({ ids, change })));
}

export const thumbUrl = (id: number) => `/api/thumbs/${id}`;
