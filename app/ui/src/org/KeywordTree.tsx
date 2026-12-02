import { useMemo, useState } from "react";
import type { Keyword } from "../api/org";
import { keywordTree, type KwNode } from "./keywords";

interface Props {
  keywords: Keyword[];
  selected: number[] | undefined;
  mode: "any" | "all";
  onChange: (ids: number[] | undefined, mode: "any" | "all") => void;
  onContext: (k: Keyword, e: React.MouseEvent) => void;
}

/** Keyword tree as a filter: click toggles a keyword (it matches its children too). */
export function KeywordTree({ keywords, selected, mode, onChange, onContext }: Props) {
  const [open, setOpen] = useState<Set<number>>(new Set());
  const [shut, setShut] = useState(false);
  const tree = useMemo(() => keywordTree(keywords), [keywords]);
  const on = new Set(selected ?? []);
  const toggle = (id: number) => {
    const next = new Set(on);
    if (next.has(id)) next.delete(id);
    else next.add(id);
    onChange(next.size ? [...next] : undefined, mode);
  };
  const row = (n: KwNode, depth: number): React.ReactNode => {
    const isOpen = open.has(n.k.id);
    return (
      <div key={n.k.id}>
        <div
          className={`tree-row${on.has(n.k.id) ? " on" : ""}`}
          style={{ paddingLeft: 8 + depth * 14 }}
          onClick={() => toggle(n.k.id)}
          onContextMenu={(e) => {
            e.preventDefault();
            onContext(n.k, e);
          }}
          title={n.kids.length ? "Matches this keyword and every keyword below it" : undefined}
        >
          <span
            className="twisty"
            onClick={(e) => {
              e.stopPropagation();
              const next = new Set(open);
              if (isOpen) next.delete(n.k.id);
              else next.add(n.k.id);
              setOpen(next);
            }}
          >
            {n.kids.length ? (isOpen ? "▾" : "▸") : ""}
          </span>
          <span className="kw-check">{on.has(n.k.id) ? "✓" : ""}</span>
          <span className="tree-name">{n.k.name}</span>
          <span className="tree-count" title={n.kids.length ? "Tagged here plus below (a photo can count twice)" : "Photos tagged"}>
            {(n.kids.length ? n.sum : n.k.count).toLocaleString()}
          </span>
        </div>
        {isOpen && n.kids.map((k) => row(k, depth + 1))}
      </div>
    );
  };
  return (
    <div className="tree kw-tree">
      <div className="panel-title with-action">
        <span className="title-toggle" onClick={() => setShut(!shut)}>
          {shut ? "▸" : "▾"} Keywords
        </span>
        {(selected?.length ?? 0) > 1 && (
          <span className="seg mini">
            {(["any", "all"] as const).map((m) => (
              <button key={m} className={`chip${mode === m ? " on" : ""}`} onClick={() => onChange(selected, m)} title={m === "any" ? "Photos with any of these" : "Photos with all of these"}>
                {m}
              </button>
            ))}
          </span>
        )}
        {selected?.length ? (
          <button className="add-folder" onClick={() => onChange(undefined, mode)}>
            Clear
          </button>
        ) : null}
      </div>
      {!shut && tree.map((n) => row(n, 0))}
      {!shut && !keywords.length && <div className="dim pad">No keywords yet. Add one from the right panel or press K.</div>}
    </div>
  );
}
