import { connectEvents, json, ok } from "../api/client";
import type { EditDoc } from "./doc";
import { decodeHistogram } from "./histogram";
import type { Format } from "./exportName";

const send = (method: string, body?: unknown): RequestInit => ({
  method,
  headers: { "content-type": "application/json" },
  body: body === undefined ? undefined : JSON.stringify(body),
});
const getJson = async <T>(url: string, init?: RequestInit): Promise<T> => (await ok(await fetch(url, init))).json();

export const getEdit = (id: number) => getJson<unknown>(`/api/photos/${id}/edit`);

export interface Saved {
  edit_ver: number;
  thumb_ver: number;
  changed: boolean;
  label: string;
  doc: EditDoc;
}
export const putEdit = (id: number, doc: EditDoc, label?: string) => getJson<Saved>(`/api/photos/${id}/edit`, send("PUT", { doc, label }));

export interface HistoryEntry {
  n: number;
  time: number;
  label: string;
}
export const getHistory = (id: number) => getJson<HistoryEntry[]>(`/api/photos/${id}/history`);
export const restoreHistory = (id: number, n: number) => getJson<Saved>(`/api/photos/${id}/history/${n}/restore`, { method: "POST" });

export interface Rendered {
  url: string;
  hist: number[][] | null;
  w: number;
  h: number;
}
/** One render as an object URL (the caller revokes it), with its histogram and size. */
export async function render(id: number, doc: EditDoc, edge: number, before = false, signal?: AbortSignal): Promise<Rendered> {
  const r = await ok(await fetch("/api/render", { ...json({ id, doc, edge: Math.round(edge), before }), signal }));
  const [w, h] = (r.headers.get("x-nr-size") ?? "0x0").split("x").map(Number);
  const hist = decodeHistogram(r.headers.get("x-nr-histogram"));
  return { url: URL.createObjectURL(await r.blob()), hist, w, h };
}

export interface Preset {
  id: number;
  name: string;
  doc: Partial<EditDoc>;
}
export const getPresets = () => getJson<Preset[]>("/api/presets");
export const createPreset = (name: string, doc: unknown) => getJson<Preset>("/api/presets", json({ name, doc }));
export const renamePreset = (id: number, name: string) => getJson<Preset>(`/api/presets/${id}`, send("PATCH", { name }));
export const deletePreset = (id: number) => getJson<unknown>(`/api/presets/${id}`, { method: "DELETE" });

export interface Lut {
  id: number;
  name: string;
  kind: string;
  size: number;
}
export const getLuts = () => getJson<Lut[]>("/api/luts");
export const importLut = (path: string) => getJson<Lut & { new: boolean }>("/api/luts", json({ path }));
export const deleteLut = (id: number) => getJson<unknown>(`/api/luts/${id}`, { method: "DELETE" });

export const applyEdits = (ids: number[], doc: unknown, mode: "merge" | "replace", label?: string) =>
  getJson<{ job: number; count: number; changed: [number, number][] }>("/api/edits/apply", json({ ids, doc, mode, label }));
export const virtualCopy = (id: number) => getJson<{ id: number }>(`/api/photos/${id}/virtual`, { method: "POST" });

export interface ExportReq {
  ids: number[];
  format: Format | "original";
  quality?: number;
  long_edge?: number;
  folder: string;
  name: string;
  metadata: "all" | "copyright" | "none";
}
export const startExport = (req: ExportReq) => getJson<{ job: number }>("/api/export", json(req));

export type DevEvent =
  | { type: "thumb"; id: number; ver: number }
  | { type: "export"; job: number; done: number; total: number; failed: number }
  | { type: "job"; kind?: string; job?: number; done: number; total: number }
  | { type: string };

const listeners = new Set<(e: DevEvent) => void>();
let stop: (() => void) | null = null;
/** Core events for develop and export, on one socket shared while anyone listens. */
export function onDevEvent(fn: (e: DevEvent) => void): () => void {
  listeners.add(fn);
  stop ??= connectEvents((e) => listeners.forEach((l) => l(e as DevEvent)));
  return () => {
    listeners.delete(fn);
    if (!listeners.size && stop) (stop(), (stop = null));
  };
}
