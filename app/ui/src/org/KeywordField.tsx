import { useMemo, useState } from "react";
import { cleanPath, exactMatch, suggest, type Chip } from "./keywords";

/** A picked keyword: an existing id, or a new path to create. */
export interface Pick {
  id?: number;
  path: string;
}

interface InputProps {
  paths: Map<number, string>;
  onPick: (p: Pick, e: React.KeyboardEvent | React.MouseEvent) => void;
  placeholder?: string;
  autoFocus?: boolean;
  /** Keep the suggestion list open below the input (the K palette). */
  list?: boolean;
  /** Offer "Create" for a path no keyword has. */
  create?: boolean;
  onEscape?: () => void;
  disabled?: boolean;
  limit?: number;
  /** Extra text on each suggestion, e.g. "(2 of 3)". */
  note?: (id: number) => string;
}

/** Splits `places/Norway/Lofoten` into a dim parent path and the keyword's own name. */
export function PathLabel({ path }: { path: string }) {
  const i = path.lastIndexOf("/");
  return (
    <>
      {i >= 0 && <span className="kw-parent">{path.slice(0, i + 1)}</span>}
      <span className="kw-name">{path.slice(i + 1)}</span>
    </>
  );
}

/** Text field with keyword path suggestions: ↑/↓ choose, Enter picks, Tab completes the path. */
export function KeywordInput({ paths, onPick, placeholder, autoFocus, list, create = true, onEscape, disabled, limit = 8, note }: InputProps) {
  const [text, setText] = useState("");
  const [at, setAt] = useState(0);
  const [open, setOpen] = useState(false);
  const found = useMemo(() => suggest(text, paths, limit), [text, paths, limit]);
  const clean = cleanPath(text);
  const exact = clean ? exactMatch(clean, paths) : undefined;
  const options: Pick[] = [...found];
  if (create && clean && exact === undefined) options.push({ path: clean });
  const pick = (p: Pick | undefined, e: React.KeyboardEvent | React.MouseEvent) => {
    if (!p) return;
    onPick(p, e);
    setText("");
    setAt(0);
  };
  const shown = (list || open) && options.length > 0;
  return (
    <div className={`kw-input${list ? " as-list" : ""}`}>
      <input
        value={text}
        disabled={disabled}
        autoFocus={autoFocus}
        spellCheck={false}
        placeholder={placeholder ?? "Add keyword…"}
        onChange={(e) => {
          setText(e.target.value);
          setAt(0);
          setOpen(true);
        }}
        onFocus={() => setOpen(true)}
        onBlur={() => setTimeout(() => setOpen(false), 150)}
        onKeyDown={(e) => {
          e.stopPropagation();
          if (e.key === "ArrowDown" || e.key === "ArrowUp") {
            e.preventDefault();
            const n = options.length || 1;
            setAt((a) => (a + (e.key === "ArrowDown" ? 1 : n - 1)) % n);
          } else if (e.key === "Enter") {
            e.preventDefault();
            pick(options[at], e);
          } else if (e.key === "Tab" && options[at]) {
            e.preventDefault();
            setText(options[at].path + "/");
          } else if (e.key === "Escape") {
            if (text) setText("");
            else {
              e.currentTarget.blur();
              onEscape?.();
            }
          }
        }}
      />
      {shown && (
        <div className="kw-suggest" role="listbox">
          {options.map((o, i) => (
            <div
              key={o.id ?? `new:${o.path}`}
              className={`kw-opt${i === at ? " on" : ""}`}
              onMouseDown={(e) => {
                e.preventDefault();
                pick(o, e);
              }}
              onMouseEnter={() => setAt(i)}
            >
              {o.id === undefined ? (
                <span className="kw-create">
                  Create <b>{o.path}</b>
                </span>
              ) : (
                <PathLabel path={o.path} />
              )}
              {o.id !== undefined && note && <span className="kw-note">{note(o.id)}</span>}
            </div>
          ))}
        </div>
      )}
    </div>
  );
}

interface PanelProps {
  paths: Map<number, string>;
  chips: Chip[];
  /** Photos the keywords apply to; chips may cover fewer (see `sampled`). */
  targets: number;
  sampled: boolean;
  loading: boolean;
  onAdd: (p: Pick) => void;
  onRemove: (id: number) => void;
  onQuick: (id: number) => void;
}

/** Right-panel keywords: chips for the selection ("(2 of 3)" when partial) and the field. */
export function KeywordPanel({ paths, chips, targets, sampled, loading, onAdd, onRemove, onQuick }: PanelProps) {
  return (
    <div className="kw-panel">
      <div className="kw-chips">
        {chips.map((c) => {
          const partial = c.n < c.m;
          const path = paths.get(c.id) ?? `#${c.id}`;
          return (
            <span
              key={c.id}
              className={`kw-chip${partial ? " partial" : ""}`}
              title={partial ? `${path}: on ${c.n} of ${c.m} photos. Click to add it to all.` : path}
              onClick={() => partial && onAdd({ id: c.id, path })}
              onContextMenu={(e) => {
                e.preventDefault();
                onQuick(c.id);
              }}
            >
              <PathLabel path={path} />
              {partial && <span className="kw-count">({c.n.toLocaleString()} of {c.m.toLocaleString()})</span>}
              <button
                className="kw-x"
                title="Remove from these photos"
                onClick={(e) => {
                  e.stopPropagation();
                  onRemove(c.id);
                }}
              >
                ×
              </button>
            </span>
          );
        })}
        {!chips.length && <span className="dim">{loading ? "…" : targets ? "No keywords" : "No photo selected"}</span>}
      </div>
      {sampled && <div className="dim kw-sampled">Counts cover the first {chips[0]?.m.toLocaleString() ?? "500"} selected photos.</div>}
      <KeywordInput paths={paths} disabled={!targets} onPick={(p) => onAdd(p)} placeholder={targets > 1 ? `Add keyword to ${targets.toLocaleString()} photos…` : "Add keyword…"} />
    </div>
  );
}
