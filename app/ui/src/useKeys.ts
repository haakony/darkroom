import { useEffect } from "react";
import type { Mode } from "./App";
import { stepIn, type AnyLayout, type LayoutKind } from "./library/geometry";
import { changeForKey } from "./library/marks";
import { toggleOverlay } from "./people/store";
import type { Library } from "./useLibrary";

const MODE_KEYS: Record<string, Mode> = { g: "grid", e: "loupe", c: "compare", n: "survey", b: "cull", d: "develop", m: "map" };
/** Viewers showing photos in panes, where F shows face boxes. */
const FACE_MODES: Mode[] = ["loupe", "compare", "survey", "cull"];

export interface KeyCtx {
  lib: Library;
  mode: Mode;
  setMode: (m: Mode) => void;
  layout: AnyLayout | null;
  /** A dialog or menu is open: it has the keys. */
  blocked: boolean;
  targets: () => number[];
  history: (which: "undo" | "redo") => void;
  togglePanels: () => void;
  setKind: (f: (k: LayoutKind) => LayoutKind) => void;
  palette: () => void;
  exportPhotos: () => void;
  importLr: () => void;
  quick: (n: number) => void;
  stack: (unstack: boolean) => void;
  toTarget: () => void;
  toggleStack: (i: number) => void;
}

/** App keys: modes (O for People), Tab, undo, organise shortcuts in every mode; F for face boxes
 * in the viewers; arrows and marks in the grid. */
export function useKeys(c: KeyCtx) {
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const t = e.target;
      if (c.blocked) return;
      if (t instanceof HTMLInputElement || t instanceof HTMLSelectElement || t instanceof HTMLTextAreaElement) return;
      const { view, focus, selection, setFocus, setSelection } = c.lib;
      const key = e.key.toLowerCase();
      const mod = e.ctrlKey || e.metaKey;
      const plain = !mod && !e.altKey;
      const take = (f: () => void) => (e.preventDefault(), f());
      if (mod && !e.altKey && (key === "z" || (e.ctrlKey && key === "y"))) return take(() => c.history(key === "y" || e.shiftKey ? "redo" : "undo"));
      if (mod && key === "f") return take(() => document.getElementById("search")?.focus());
      if (mod && key === "g" && view?.count) return take(() => c.stack(e.shiftKey));
      if (mod && key === "b") return take(c.toTarget);
      if (mod && e.shiftKey && key === "e" && view?.count) return take(c.exportPhotos);
      if (mod && e.shiftKey && key === "i") return take(c.importLr);
      if (e.altKey && !mod && /^Digit[1-9]$/.test(e.code)) return take(() => c.quick(Number(e.code.slice(5)) - 1));
      if (e.key === "Tab" && plain) return take(c.togglePanels);
      if (plain && key === "k" && view?.count && c.mode !== "people") return take(c.palette);
      if (plain && key === "o") return take(() => c.setMode("people"));
      if (plain && key === "f" && FACE_MODES.includes(c.mode)) return take(toggleOverlay);
      if (plain && MODE_KEYS[key]) return void (view?.count && c.setMode(MODE_KEYS[key]));
      if (c.mode !== "grid" || !view) return;
      const l = c.layout;
      if (e.key.startsWith("Arrow") && l) {
        e.preventDefault();
        const next = stepIn(l, view.count, focus, e.key);
        setSelection(e.shiftKey ? new Set([...selection, focus, next]) : new Set());
        return setFocus(next);
      }
      if (e.key === "Home" || e.key === "End") return setFocus(e.key === "Home" ? 0 : view.count - 1);
      if (mod && key === "a") return take(() => setSelection(new Set(Array.from({ length: view.count }, (_, i) => i))));
      if (!plain) return;
      if (key === "j") return c.setKind((k) => (k === "uniform" ? "justified" : "uniform"));
      if (key === "s" && !e.shiftKey) return c.toggleStack(focus);
      const change = changeForKey(e.key, view.info[focus]);
      if (change) c.lib.mark(c.targets(), change);
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  });
}
