import type { Flag, MarkChange } from "../api/client";

// Matches nr_catalog::index::Marks: rating bits 0-2, flag bits 3-4, label bits 5-7.
export const rating = (info: number) => (info >>> 24) & 7;
export const label = (info: number) => (info >>> 29) & 7;
export const flag = (info: number): Flag => (["none", "pick", "reject", "none"] as const)[(info >>> 27) & 3];
export const color = (info: number) => "#" + (info & 0xffffff).toString(16).padStart(6, "0");

const flagBits: Record<Flag, number> = { none: 0, pick: 1, reject: 2 };

export function applyChange(info: number, c: MarkChange): number {
  const r = c.rating ?? rating(info);
  const f = flagBits[c.flag ?? flag(info)];
  const l = c.label ?? label(info);
  return ((info & 0xffffff) | ((r | (f << 3) | (l << 5)) << 24)) >>> 0;
}

export const LABELS = ["", "red", "yellow", "green", "blue", "purple"] as const;
export const LABEL_COLORS = ["transparent", "#d9534f", "#e6c229", "#5cb85c", "#4a90d9", "#9b59b6"];

/** Lightroom keys: 0-5 rate, 6-9 label (toggle), P/X/U flag. */
export function changeForKey(key: string, current: number): MarkChange | null {
  if (key >= "0" && key <= "5") return { rating: Number(key) };
  if (key >= "6" && key <= "9") {
    const l = Number(key) - 5;
    return { label: label(current) === l ? 0 : l };
  }
  switch (key.toLowerCase()) {
    case "p":
      return { flag: "pick" };
    case "x":
      return { flag: "reject" };
    case "u":
      return { flag: "none" };
  }
  return null;
}
