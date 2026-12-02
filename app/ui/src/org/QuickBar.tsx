import { useState } from "react";
import { KeywordInput, PathLabel, type Pick } from "./KeywordField";
import type { Chip } from "./keywords";

interface BarProps {
  ids: number[];
  paths: Map<number, string>;
  chips: Chip[];
  targets: number;
  onToggle: (id: number) => void;
  onChange: (ids: number[]) => void;
  /** Creates a keyword for a typed path and returns its id. */
  onCreate: (path: string) => Promise<number>;
}

/** Up to nine keywords one key away (Alt+1..9); edited in place, saved with the catalog. */
export function QuickBar({ ids, paths, chips, targets, onToggle, onChange, onCreate }: BarProps) {
  const [editing, setEditing] = useState(false);
  const add = async (p: Pick) => {
    const id = p.id ?? (await onCreate(p.path));
    if (!ids.includes(id) && ids.length < 9) onChange([...ids, id]);
  };
  return (
    <div className={`quickbar${editing ? " editing" : ""}`}>
      <span className="qb-title" title="Toggle a keyword on the selection with Alt+1..9">
        Quick keywords
      </span>
      {ids.map((id, i) => {
        const c = chips.find((x) => x.id === id);
        const state = !targets || !c ? "" : c.n >= targets ? " on" : " part";
        return (
          <span key={id} className={`qb-slot${state}`}>
            <button
              className="qb-key"
              disabled={!targets && !editing}
              title={`Alt+${i + 1}: ${state === " on" ? "remove from" : "add to"} the selection`}
              onClick={() => !editing && onToggle(id)}
            >
              <kbd>{i + 1}</kbd>
              <PathLabel path={(paths.get(id) ?? `#${id}`).split("/").pop()!} />
            </button>
            {editing && (
              <button className="kw-x" title="Remove from the bar" onClick={() => onChange(ids.filter((x) => x !== id))}>
                ×
              </button>
            )}
          </span>
        );
      })}
      {!ids.length && !editing && <span className="dim">none yet</span>}
      {editing && ids.length < 9 && (
        <div className="qb-add">
          <KeywordInput paths={paths} onPick={(p) => add(p)} placeholder="Add a keyword to the bar…" autoFocus onEscape={() => setEditing(false)} />
        </div>
      )}
      <button className="qb-edit" onClick={() => setEditing(!editing)}>
        {editing ? "Done" : "Edit"}
      </button>
    </div>
  );
}

interface PaletteProps {
  paths: Map<number, string>;
  chips: Chip[];
  targets: number;
  onToggle: (p: Pick) => void;
  onClose: () => void;
}

/** K: search every keyword and toggle it on the selection (or the photo in a viewer). */
export function Palette({ paths, chips, targets, onToggle, onClose }: PaletteProps) {
  const note = (id: number) => {
    const c = chips.find((x) => x.id === id);
    if (!c) return "";
    return c.n >= targets ? "✓ on all" : `on ${c.n.toLocaleString()} of ${targets.toLocaleString()}`;
  };
  return (
    <div className="modal-back" onMouseDown={onClose}>
      <div className="palette" onMouseDown={(e) => e.stopPropagation()} onKeyDown={(e) => e.stopPropagation()}>
        <div className="pal-head">
          Keyword · {targets.toLocaleString()} photo{targets === 1 ? "" : "s"}
          <span className="spacer" />
          <span className="dim">Enter toggles · Tab completes · Esc closes</span>
        </div>
        <KeywordInput
          paths={paths}
          list
          autoFocus
          limit={12}
          note={note}
          placeholder="Search keywords, or type a new path like places/Norway"
          onEscape={onClose}
          onPick={(p) => {
            onToggle(p);
            onClose();
          }}
        />
      </div>
    </div>
  );
}
