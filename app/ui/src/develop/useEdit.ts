import { useCallback, useEffect, useRef, useState } from "react";
import { getEdit, getHistory, putEdit, restoreHistory, type HistoryEntry, type Saved } from "./api";
import { normalize, type EditDoc } from "./doc";

export const SAVE_MS = 350;

/** The current photo's document: saves itself after a pause, one PUT at a time, in order. */
export function useEdit(id: number | undefined, version: number, onError: (e: unknown) => void, onSaved: (id: number, s: Saved) => void) {
  const [doc, setDocState] = useState<EditDoc | null>(null);
  const [history, setHistory] = useState<HistoryEntry[]>([]);
  const cur = useRef<{ id: number | undefined; doc: EditDoc | null; saved: string; label?: string }>({ id, doc: null, saved: "" });
  const timer = useRef(0);
  const inFlight = useRef<Promise<unknown> | null>(null);
  const cbs = useRef({ onError, onSaved });
  cbs.current = { onError, onSaved };

  const loadHistory = useCallback((pid: number) => {
    getHistory(pid).then((h) => cur.current.id === pid && setHistory(h), () => {});
  }, []);

  const save = useCallback((c = cur.current): Promise<unknown> => {
    if (c === cur.current) {
      clearTimeout(timer.current);
      timer.current = 0;
    }
    if (inFlight.current) return inFlight.current.then(() => save(c));
    if (c.id === undefined || !c.doc) return Promise.resolve();
    const { id: pid, doc: sent, label } = c;
    c.label = undefined;
    const text = JSON.stringify(sent);
    if (text === c.saved) return Promise.resolve();
    const p = putEdit(pid, sent, label).then(
      (r) => {
        c.saved = text;
        if (cur.current === c) loadHistory(pid);
        cbs.current.onSaved(pid, r);
      },
      (e) => cbs.current.onError(e),
    );
    inFlight.current = p.finally(() => (inFlight.current = null));
    return inFlight.current;
  }, []);

  const dirty = () => !!timer.current || !!inFlight.current || (!!cur.current.doc && JSON.stringify(cur.current.doc) !== cur.current.saved);

  const adopt = (pid: number, d: unknown) => {
    if (cur.current.id !== pid) return;
    const next = normalize(d);
    const text = JSON.stringify(next);
    cur.current.saved = text;
    if (JSON.stringify(cur.current.doc) !== text) {
      cur.current.doc = next;
      setDocState(next);
    }
  };

  /** Re-reads the stored document (after undo, sync or paste elsewhere) unless edits are unsaved. */
  const refresh = useCallback(() => {
    const pid = cur.current.id;
    if (pid === undefined) return;
    loadHistory(pid);
    if (dirty()) return;
    getEdit(pid).then((d) => !dirty() && adopt(pid, d), cbs.current.onError);
  }, []);

  useEffect(() => {
    void save();
    cur.current = { id, doc: null, saved: "" };
    setDocState(null);
    setHistory([]);
    if (id === undefined) return;
    getEdit(id).then((d) => adopt(id, d), cbs.current.onError);
    loadHistory(id);
  }, [id]);

  useEffect(() => {
    if (version) refresh();
  }, [version]);
  useEffect(() => () => void save(), []);

  /** A new document; a label names a discrete action and saves it at once. */
  const setDoc = useCallback((next: EditDoc, label?: string) => {
    if (cur.current.doc === null) return;
    cur.current.doc = next;
    setDocState(next);
    if (label) {
      cur.current.label = label;
      void save();
    } else {
      clearTimeout(timer.current);
      timer.current = window.setTimeout(() => save(), SAVE_MS);
    }
  }, []);

  const restore = useCallback(async (n: number) => {
    const pid = cur.current.id;
    if (pid === undefined) return;
    await save();
    restoreHistory(pid, n).then((r) => {
      adopt(pid, r.doc);
      loadHistory(pid);
      cbs.current.onSaved(pid, r);
    }, cbs.current.onError);
  }, []);

  return { doc, history, setDoc, save, refresh, restore };
}
