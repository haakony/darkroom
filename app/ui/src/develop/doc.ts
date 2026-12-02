/** The edit document (docs/contracts/m3.md); missing keys mean defaults. */
export type Point = [number, number];
export interface Crop {
  x: number;
  y: number;
  w: number;
  h: number;
  angle: number;
}
export interface LutRef {
  id: number;
  strength: number;
  space?: "srgb" | "linear";
}
export interface EditDoc {
  v: number;
  wb: { temp: number; tint: number };
  exposure: number;
  contrast: number;
  highlights: number;
  shadows: number;
  whites: number;
  blacks: number;
  curve: Point[];
  hsl: { hue: number[]; sat: number[]; lum: number[] };
  vibrance: number;
  saturation: number;
  lut: LutRef | null;
  crop: Crop | null;
  sharpen: { amount: number; radius: number };
  nr: { luma: number; color: number };
}

const zeros = () => [0, 0, 0, 0, 0, 0, 0, 0];
export const defaultDoc = (): EditDoc => ({
  v: 1,
  wb: { temp: 0, tint: 0 },
  exposure: 0,
  contrast: 0,
  highlights: 0,
  shadows: 0,
  whites: 0,
  blacks: 0,
  curve: [
    [0, 0],
    [1, 1],
  ],
  hsl: { hue: zeros(), sat: zeros(), lum: zeros() },
  vibrance: 0,
  saturation: 0,
  lut: null,
  crop: null,
  sharpen: { amount: 0, radius: 1 },
  nr: { luma: 0, color: 0 },
});

export const BANDS = ["Red", "Orange", "Yellow", "Green", "Aqua", "Blue", "Purple", "Magenta"];

type Json = unknown;
const isObj = (v: Json): v is Record<string, Json> => typeof v === "object" && v !== null && !Array.isArray(v);

/** Key-by-key merge like the core's `doc::merge`: objects merge, anything else replaces. */
export function mergeJson(base: Json, patch: Json): Json {
  if (!isObj(base) || !isObj(patch)) return structuredClone(patch);
  const out: Record<string, Json> = { ...base };
  for (const [k, v] of Object.entries(patch)) out[k] = k in out ? mergeJson(out[k], v) : structuredClone(v);
  return out;
}

/** A full document from a stored, partial or null one. */
export function normalize(d: Json): EditDoc {
  return mergeJson(defaultDoc(), isObj(d) ? d : {}) as EditDoc;
}

/** Merges a partial document (preset, paste) into a full one. */
export const mergeDoc = (doc: EditDoc, patch: Partial<EditDoc> | Record<string, Json>): EditDoc => normalize(mergeJson(doc, patch));

export const sameDoc = (a: Json, b: Json) => JSON.stringify(normalize(a)) === JSON.stringify(normalize(b));
export const isDefault = (d: Json) => sameDoc(d, null);

/** A slider's place in the document, as a dotted path ("wb.temp", "hsl.sat.3"). */
export function getAt(doc: EditDoc, path: string): number {
  let v: Json = doc;
  for (const k of path.split(".")) v = (v as Record<string, Json>)[k];
  return typeof v === "number" ? v : 0;
}

/** A copy of `doc` with the value at `path` replaced; untouched branches are shared. */
export function setAt(doc: EditDoc, path: string, value: number): EditDoc {
  const keys = path.split(".");
  const put = (node: Json, i: number): Json => {
    if (i === keys.length) return value;
    const k = keys[i];
    if (Array.isArray(node)) {
      const out = node.slice();
      out[Number(k)] = put(node[Number(k)], i + 1);
      return out;
    }
    const o = node as Record<string, Json>;
    return { ...o, [k]: put(o[k], i + 1) };
  };
  return put(doc, 0) as EditDoc;
}

/** The value a slider resets to on a double-click of its label. */
export const defaultAt = (path: string) => getAt(defaultDoc(), path);
export const resetAt = (doc: EditDoc, path: string) => setAt(doc, path, defaultAt(path));

/** What Copy settings and Sync carry: everything but the crop, which is per photo. */
export function settingsToCopy(doc: EditDoc): Partial<EditDoc> {
  const { crop: _crop, ...rest } = structuredClone(doc);
  return rest;
}

/** A preset saved from the current photo: only what differs from the defaults, never the crop. */
export function presetFrom(doc: EditDoc): Record<string, Json> {
  const base = defaultDoc() as unknown as Record<string, Json>;
  const out: Record<string, Json> = {};
  for (const [k, v] of Object.entries(settingsToCopy(doc))) {
    if (k !== "v" && JSON.stringify(v) !== JSON.stringify(base[k])) out[k] = v;
  }
  return out;
}

/** The document a render request sends: the crop left out while the crop tool is open. */
export const renderDoc = (doc: EditDoc, cropping: boolean): EditDoc => (cropping ? { ...doc, crop: null } : doc);
