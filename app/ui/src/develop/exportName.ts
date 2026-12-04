/** Export file names, as the core builds them (`nr_image::export::file_stem`). */
export const TOKENS = ["{name}", "{seq}", "{date}"] as const;
export const NAME_PRESETS = ["{name}", "{name}_{seq}", "{date}_{seq}"];

/** `YYYY-MM-DD` of a Unix time in UTC (capture times are stored as local wall time). */
export function dateOf(t: number): string {
  return new Date(t * 1000).toISOString().slice(0, 10);
}

/** The file stem for photo `seq` of `total`; sequence numbers have at least 3 digits. */
export function fileStem(template: string, name: string, seq: number, total: number, date: string): string {
  const width = Math.max(3, String(total).length);
  const s = template
    .split("{name}").join(name)
    .split("{seq}").join(String(seq).padStart(width, "0"))
    .split("{date}").join(date);
  const clean = [...s]
    .map((c) => ('/\\:*?"<>|'.includes(c) || c.charCodeAt(0) < 32 || c.charCodeAt(0) === 127 ? "_" : c))
    .join("")
    .trim()
    .replace(/^\.+|\.+$/g, "")
    .trim();
  return clean ? [...clean].slice(0, 200).join("") : `export_${String(seq).padStart(width, "0")}`;
}

export const EXT = { jpeg: "jpg", tiff: "tif", png: "png" } as const;
export type Format = keyof typeof EXT;

/** "IMG_0001.jpg" from "/x/IMG_0001.ARW". */
export const stemOf = (fileName: string) => fileName.replace(/\.[^.]*$/, "");
/** "ARW" from "IMG_0001.ARW": the extension an original keeps. */
export const extOf = (fileName: string) => /\.([^.]*)$/.exec(fileName)?.[1] ?? "";

/** The template with `token` inserted at the cursor (or appended), and the new cursor. */
export function insertToken(template: string, token: string, at: number | null): [string, number] {
  const i = at === null ? template.length : Math.max(0, Math.min(template.length, at));
  return [template.slice(0, i) + token + template.slice(i), i + token.length];
}

/** A folder path the core accepts: absolute on Unix or Windows. */
export const isAbsolute = (p: string) => /^(\/|[A-Za-z]:[\\/]|\\\\)/.test(p.trim());
