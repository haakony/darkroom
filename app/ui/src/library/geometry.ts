import { isFirstRow, justifiedBox, stepJustified, visibleJustified, type Justified } from "./justified";
import { cellTop, sectionOfIndex, step, visibleItems, type Item, type Layout } from "./layout";

/** Either grid layout; the grid, scrubber and keys go through these helpers only. */
export type AnyLayout = Layout | Justified;
export type LayoutKind = AnyLayout["kind"];

export const itemsIn = (l: AnyLayout, offset: number, height: number, overscan = 0): Item[] =>
  l.kind === "justified" ? visibleJustified(l, offset, height, overscan) : visibleItems(l, offset, height, overscan);

/** Vertical extent of one photo's box. */
export function boxOf(l: AnyLayout, index: number): { top: number; height: number } {
  if (l.kind === "justified") return justifiedBox(l, index);
  return { top: cellTop(l, index), height: l.cellH };
}

/** Scroll offset that shows `index` at the top, with its section header when it is in the first row. */
export function anchorTop(l: AnyLayout, index: number): number {
  const top = boxOf(l, index).top;
  const sec = l.sections[sectionOfIndex(l, index)];
  if (!sec?.label) return top;
  const first = l.kind === "justified" ? isFirstRow(l, index) : index - sec.start < l.cols;
  return first ? top - l.header : top;
}

export const stepIn = (l: AnyLayout, count: number, index: number, key: string): number =>
  l.kind === "justified" ? stepJustified(l, count, index, key) : step(l, count, index, key);

const DAYS = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
const MONTHS = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];

/** "2025-10-27" -> "Monday 27 October 2025"; other labels pass through. */
export function dayTitle(label: string): string {
  const m = /^(\d{4})-(\d{2})-(\d{2})$/.exec(label);
  if (!m) return label;
  const d = new Date(Date.UTC(+m[1], +m[2] - 1, +m[3]));
  return `${DAYS[d.getUTCDay()]} ${d.getUTCDate()} ${MONTHS[d.getUTCMonth()]} ${d.getUTCFullYear()}`;
}
