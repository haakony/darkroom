import { useEffect, useRef, useState } from "react";
import type { ViewerProps } from "../loupe";
import * as api from "./api";
import { defaultDoc, mergeDoc, presetFrom, settingsToCopy, type EditDoc } from "./doc";
import type { useEdit } from "./useEdit";

/** Settings on the clipboard (Copy), kept for the session across photos and viewers. */
let clipboard: Partial<EditDoc> | null = null;

interface Ctx {
  p: ViewerProps;
  id: number | undefined;
  doc: EditDoc | null;
  edit: ReturnType<typeof useEdit>;
  setNotice(s: string): void;
}

const plural = (n: number, w: string) => `${n.toLocaleString("en")} ${w}${n === 1 ? "" : "s"}`;

/** Presets, LUTs, copy/paste, sync, reset, virtual copy and the filmstrip's selection clicks. */
export function useActions(c: Ctx) {
  const { p, id, doc, edit, setNotice } = c;
  const [presets, setPresets] = useState<api.Preset[]>([]);
  const [luts, setLuts] = useState<api.Lut[]>([]);
  const [clip, setClip] = useState(clipboard);
  const pending = useRef<number | null>(null);
  const fail = (e: unknown) => setNotice(String((e as Error)?.message ?? e).replace(/^\d+ /, ""));
  const loadPresets = () => api.getPresets().then(setPresets, fail);
  const loadLuts = () => api.getLuts().then(setLuts, fail);
  useEffect(() => void (loadPresets(), loadLuts()), []);

  // A new virtual copy shows up once the view reloads: focus it then.
  useEffect(() => {
    if (pending.current === null) return;
    const i = p.view.ids.indexOf(pending.current);
    if (i >= 0) (p.onFocus(i), (pending.current = null));
  }, [p.view]);

  const a = {
    presets,
    luts,
    clip,
    applyPreset: (pr: api.Preset) => doc && edit.setDoc(mergeDoc(doc, pr.doc), `Preset: ${pr.name}`),
    savePreset: (name: string) =>
      doc && api.createPreset(name, presetFrom(doc)).then(() => (loadPresets(), setNotice(`Saved preset “${name}”`)), fail),
    renamePreset: (pr: api.Preset, name: string) => api.renamePreset(pr.id, name).then(loadPresets, fail),
    deletePreset: (pr: api.Preset) => api.deletePreset(pr.id).then(() => (loadPresets(), setNotice(`Deleted preset “${pr.name}”`)), fail),
    importLut: async (path: string) => {
      const lut = await api.importLut(path);
      await loadLuts();
      if (doc) edit.setDoc({ ...doc, lut: { id: lut.id, strength: 1, space: "srgb" } }, `LUT: ${lut.name}`);
      setNotice(lut.new ? `Imported LUT “${lut.name}”` : `“${lut.name}” was already in the catalog`);
    },
    deleteLut: (l: api.Lut) =>
      api.deleteLut(l.id).then(() => {
        loadLuts();
        if (doc?.lut?.id === l.id) edit.setDoc({ ...doc, lut: null }, "LUT: none");
      }, fail),
    copy: () => {
      if (!doc) return;
      setClip((clipboard = settingsToCopy(doc)));
      setNotice("Copied settings (all but the crop)");
    },
    paste: () => {
      if (!doc || !clipboard) return setNotice("Nothing copied yet: Ctrl+Shift+C copies settings");
      edit.setDoc(mergeDoc(doc, clipboard), "Paste settings");
    },
    reset: () => doc && edit.setDoc(defaultDoc(), "Reset"),
    sync: async (n: number) => {
      if (!doc || !n) return;
      const ids = [...p.selection].filter((i) => i !== p.focus).map((i) => p.view.ids[i]);
      await edit.save();
      api.applyEdits(ids, settingsToCopy(doc), "merge", "Sync settings").then((r) => setNotice(`Synced settings to ${plural(r.count, "photo")}`), fail);
    },
    virtualCopy: async () => {
      if (id === undefined) return;
      await edit.save();
      try {
        const r = await api.virtualCopy(id);
        pending.current = r.id;
        if (p.spec && p.onSpec) p.onSpec({ ...p.spec });
        setNotice("Virtual copy made");
      } catch (e) {
        fail(e);
      }
    },
    pick: (i: number, e: React.MouseEvent) => {
      if (e.ctrlKey || e.metaKey) {
        const next = new Set(p.selection);
        next.add(p.focus);
        if (next.has(i) && i !== p.focus) next.delete(i);
        else next.add(i);
        return p.onSelection(next);
      }
      if (e.shiftKey) {
        const next = new Set(p.selection);
        for (let k = Math.min(p.focus, i); k <= Math.max(p.focus, i); k++) next.add(k);
        return p.onSelection(next);
      }
      if (!p.selection.has(i)) p.onSelection(new Set());
      p.onFocus(i);
    },
  };

  // Ctrl combos reach App first; these three are develop's own (docs/contracts/m3ui.md).
  const ref = useRef(a);
  ref.current = a;
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const t = e.target;
      if (t instanceof HTMLInputElement || t instanceof HTMLTextAreaElement || t instanceof HTMLSelectElement) return;
      if (!(e.ctrlKey || e.metaKey) || e.altKey || document.querySelector(".modal-back")) return;
      const f = e.shiftKey && e.code === "KeyC" ? ref.current.copy : e.shiftKey && e.code === "KeyV" ? ref.current.paste : !e.shiftKey && e.code === "Quote" ? ref.current.virtualCopy : null;
      if (f) (e.preventDefault(), f());
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);
  return a;
}
