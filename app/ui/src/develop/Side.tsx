import { useState } from "react";
import type { HistoryEntry, Preset } from "./api";
import { Section } from "./Panel";

interface PresetProps {
  presets: Preset[];
  onApply(p: Preset): void;
  onSave(name: string): void;
  onRename(p: Preset, name: string): void;
  onDelete(p: Preset): void;
}

function NameInput({ initial, onDone }: { initial: string; onDone(name: string | null): void }) {
  const [v, setV] = useState(initial);
  return (
    <input
      autoFocus
      className="dv-name"
      value={v}
      onChange={(e) => setV(e.currentTarget.value)}
      onBlur={() => onDone(v.trim() || null)}
      onKeyDown={(e) => {
        if (e.key === "Enter") e.currentTarget.blur();
        if (e.key === "Escape") (setV(""), onDone(null));
      }}
    />
  );
}

/** Presets: click applies (merges), + saves the current settings, double-click renames. */
export function Presets({ presets, onApply, onSave, onRename, onDelete }: PresetProps) {
  const [adding, setAdding] = useState(false);
  const [renaming, setRenaming] = useState<number | null>(null);
  const [confirm, setConfirm] = useState<number | null>(null);
  const add = (
    <button className="dv-icon" title="Save the current settings as a preset" onClick={(e) => (e.stopPropagation(), setAdding(true))}>
      +
    </button>
  );
  return (
    <Section title="Presets" extra={add}>
      {adding && <NameInput initial="" onDone={(n) => (setAdding(false), n && onSave(n))} />}
      {!presets.length && !adding && <div className="dv-dim dv-pad">No presets yet: + saves the current settings (without the crop).</div>}
      <div className="dv-list">
        {presets.map((p) =>
          renaming === p.id ? (
            <NameInput key={p.id} initial={p.name} onDone={(n) => (setRenaming(null), n && n !== p.name && onRename(p, n))} />
          ) : (
            <div key={p.id} className="dv-item">
              <button className="dv-item-main" title="Apply · double-click to rename" onClick={() => onApply(p)} onDoubleClick={() => setRenaming(p.id)}>
                {p.name}
              </button>
              {confirm === p.id ? (
                <button className="dv-danger" onClick={() => (setConfirm(null), onDelete(p))} onBlur={() => setConfirm(null)} autoFocus>
                  Delete?
                </button>
              ) : (
                <>
                  <button className="dv-x" title="Rename" onClick={() => setRenaming(p.id)}>
                    ✎
                  </button>
                  <button className="dv-x" title="Delete" onClick={() => setConfirm(p.id)}>
                    ×
                  </button>
                </>
              )}
            </div>
          ),
        )}
      </div>
    </Section>
  );
}

const time = (t: number) => {
  const d = new Date(t * 1000);
  const today = new Date().toDateString() === d.toDateString();
  return today ? d.toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" }) : d.toLocaleDateString();
};

/** History, newest first; a click restores that step (as a new step, so it can be undone). */
export function History({ history, onRestore }: { history: HistoryEntry[]; onRestore(n: number): void }) {
  const list = history.slice().reverse();
  return (
    <Section title="History">
      {!list.length && <div className="dv-dim dv-pad">No edits yet.</div>}
      <div className="dv-list dv-history">
        {list.map((h, k) => (
          <button key={h.n} className={`dv-item-main${k === 0 ? " current" : ""}`} title={k ? "Restore this step" : "Current state"} onClick={() => k && onRestore(h.n)}>
            <span>{h.label}</span>
            <span className="dv-dim">{time(h.time)}</span>
          </button>
        ))}
        {list.length > 0 && (
          <button className="dv-item-main" title="Restore the unedited photo" onClick={() => onRestore(0)}>
            <span className="dv-dim">Import (unedited)</span>
          </button>
        )}
      </div>
    </Section>
  );
}
