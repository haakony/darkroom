import type { Album } from "../api/org";
import type { MenuItem } from "./Dialogs";

export interface PhotoMenuCtx {
  count: number;
  /** Size of the focused photo's stack (0 when unstacked) and whether it is unfolded. */
  stack: number;
  unfolded: boolean;
  missing: boolean;
  target: Album | undefined;
  /** The manual album being viewed, if any. */
  inAlbum: Album | undefined;
  /** Where "Stack bursts" works without a selection: "in this folder" or "in this view". */
  scope: string;
  canReveal: boolean;
  keyword: () => void;
  addToTarget: () => void;
  removeFromAlbum: () => void;
  stackSel: () => void;
  unstackSel: () => void;
  toggleStack: () => void;
  auto: (by: "burst" | "pair") => void;
  locate: () => void;
  forget: () => void;
  reveal: () => void;
  exportAs: (format: "jpeg" | "original") => void;
}

const n = (c: number) => (c > 1 ? `${c.toLocaleString()} photos` : "photo");

/** The grid's right-click menu for the selection (or the photo under the pointer). */
export function photoMenu(c: PhotoMenuCtx): MenuItem[] {
  const items: MenuItem[] = [
    { label: `Keyword ${n(c.count)}…`, hint: "K", onClick: c.keyword },
    {
      label: c.target ? `Add to “${c.target.name}”` : "Add to target album",
      hint: "Ctrl+B",
      disabled: !c.target,
      onClick: c.addToTarget,
    },
  ];
  if (c.inAlbum) items.push({ label: `Remove from “${c.inAlbum.name}”`, onClick: c.removeFromAlbum });
  items.push("sep");
  if (!c.missing) {
    items.push({ label: `Export ${n(c.count)} as JPEG…`, hint: "Shift+Ctrl+E", onClick: () => c.exportAs("jpeg") });
    items.push({ label: `Export ${c.count > 1 ? `${c.count.toLocaleString()} originals` : "original"}…`, onClick: () => c.exportAs("original") });
    items.push("sep");
  }
  if (c.stack > 1) items.push({ label: c.unfolded ? "Fold stack" : `Unfold stack of ${c.stack}`, hint: "S", onClick: c.toggleStack });
  items.push({ label: "Stack selection", hint: "Ctrl+G", disabled: c.count < 2, onClick: c.stackSel });
  items.push({ label: "Unstack", hint: "Shift+Ctrl+G", onClick: c.unstackSel });
  const where = c.count > 1 ? "in selection" : c.scope;
  items.push({ label: `Stack bursts ${where}`, onClick: () => c.auto("burst") });
  items.push({ label: `Stack RAW+JPEG pairs ${where}`, onClick: () => c.auto("pair") });
  if (c.missing) {
    items.push("sep", { label: "Locate…", onClick: c.locate }, { label: "Forget missing…", danger: true, onClick: c.forget });
  } else if (c.canReveal) {
    items.push("sep", { label: "Show in folder", onClick: c.reveal });
  }
  return items;
}
