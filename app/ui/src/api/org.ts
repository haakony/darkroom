import { fetchView, json, ok, type Filter } from "./client";

export interface Keyword {
  id: number;
  parent: number | null;
  name: string;
  /** Photos tagged with this keyword directly. */
  count: number;
}

export type AlbumKind = "set" | "manual" | "smart";

export interface Album {
  id: number;
  parent: number | null;
  name: string;
  kind: AlbumKind;
  count: number;
  spec: Filter | null;
}

export interface Settings {
  xmp_write: boolean;
  /** True when `NR_XMP_WRITE=0` turned auto-write off for this run, whatever the setting says. */
  xmp_env_off?: boolean;
  quick_keywords?: number[];
  /** MapLibre style URL of the map view; saving blank restores the default. */
  map_style?: string;
}

const call = async (url: string, method: string, body?: unknown) =>
  (await ok(await fetch(url, body === undefined ? { method } : { ...json(body), method }))).json();

/** Throws the core's plain message (400/404 bodies are meant to be shown). */
async function plain(url: string, method: string, body?: unknown) {
  const r = await fetch(url, body === undefined ? { method } : { ...json(body), method });
  if (!r.ok) throw new Error((await r.text()) || `${r.status}`);
  return r.json();
}

export const fetchKeywords = (): Promise<Keyword[]> => call("/api/keywords", "GET");
export const createKeyword = async (path: string): Promise<number> => (await plain("/api/keywords", "POST", { path })).id;
export const deleteKeyword = (id: number) => plain(`/api/keywords/${id}`, "DELETE");

/** Adds keywords (ids or `a/b/c` paths, created when missing) and removes ids. */
export const tagPhotos = (ids: number[], add: (number | string)[], remove: number[] = []) =>
  plain("/api/photos/keywords", "POST", { ids, add, remove });

export const fetchAlbums = (): Promise<Album[]> => call("/api/albums", "GET");
export const createAlbum = async (name: string, kind: AlbumKind, parent?: number | null, spec?: Filter): Promise<number> =>
  (await plain("/api/albums", "POST", { name, kind, parent: parent ?? null, spec: spec ?? null })).id;
export const editAlbum = (id: number, patch: { name?: string; parent?: number | null; spec?: Filter }) =>
  plain(`/api/albums/${id}`, "PATCH", patch);
export const deleteAlbum = (id: number) => plain(`/api/albums/${id}`, "DELETE");
export const albumPhotos = (id: number, add: number[], remove: number[] = [], before?: number) =>
  plain(`/api/albums/${id}/photos`, "POST", { add, remove, before });

export const createStack = (ids: number[], top?: number) => plain("/api/stacks", "POST", { ids, top });
export const unstack = (id: number) => plain(`/api/stacks/${id}`, "DELETE");
export const autoStack = (ids: number[], by: "burst" | "pair"): Promise<{ ids: number[] }> =>
  plain("/api/stacks/auto", "POST", { ids, by });

export const relinkRoot = (id: number, path: string) => plain(`/api/roots/${id}/relink`, "POST", { path });
export const relinkPhoto = (id: number, path: string) => plain("/api/photos/relink", "POST", { id, path });
export const forgetMissing = (ids: number[]): Promise<{ removed: number[] }> => plain("/api/photos/forget-missing", "POST", { ids });

/** Settings, or the defaults when the core predates the settings endpoint. */
export async function fetchSettings(): Promise<Settings> {
  const r = await fetch("/api/settings");
  return r.ok ? r.json() : { xmp_write: true };
}
export const putSettings = (s: Partial<Settings>): Promise<Settings> => plain("/api/settings", "PUT", s);

/** Photos a filter matches, by fetching ids only (no extras). */
export async function countMatching(filter: Filter, signal?: AbortSignal): Promise<number> {
  return (await fetchView({ filter, sort: "time", desc: true }, signal)).count;
}
