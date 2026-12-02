import { useMemo, useState } from "react";
import type { Folder } from "../api/client";

interface Props {
  folders: Folder[];
  total: number;
  selected: number | undefined;
  onSelect: (id: number | undefined) => void;
}

interface Node {
  f: Folder;
  kids: Node[];
  total: number;
}

export function FolderTree({ folders, total, selected, onSelect }: Props) {
  const [open, setOpen] = useState<Set<number>>(new Set());
  const roots = useMemo(() => {
    const nodes = new Map<number, Node>(folders.map((f) => [f.id, { f, kids: [], total: f.count }]));
    const top: Node[] = [];
    for (const n of nodes.values()) {
      const p = n.f.parent != null ? nodes.get(n.f.parent) : undefined;
      (p ? p.kids : top).push(n);
    }
    const sum = (n: Node): number => (n.total = n.f.count + n.kids.reduce((a, k) => a + sum(k), 0));
    const sort = (ns: Node[]) => {
      ns.sort((a, b) => a.f.name.localeCompare(b.f.name, undefined, { numeric: true }));
      ns.forEach((n) => sort(n.kids));
    };
    top.forEach(sum);
    sort(top);
    return top;
  }, [folders]);

  const row = (n: Node, depth: number): React.ReactNode => {
    const isOpen = open.has(n.f.id);
    return (
      <div key={n.f.id}>
        <div
          className={`tree-row${selected === n.f.id ? " on" : ""}`}
          style={{ paddingLeft: 8 + depth * 14 }}
          onClick={() => onSelect(n.f.id)}
        >
          <span
            className="twisty"
            onClick={(e) => {
              e.stopPropagation();
              const next = new Set(open);
              if (isOpen) next.delete(n.f.id);
              else next.add(n.f.id);
              setOpen(next);
            }}
          >
            {n.kids.length ? (isOpen ? "▾" : "▸") : ""}
          </span>
          <span className="tree-name">{n.f.name}</span>
          <span className="tree-count">{n.total.toLocaleString()}</span>
        </div>
        {isOpen && n.kids.map((k) => row(k, depth + 1))}
      </div>
    );
  };

  return (
    <div className="tree">
      <div className="panel-title">Library</div>
      <div className={`tree-row${selected === undefined ? " on" : ""}`} onClick={() => onSelect(undefined)}>
        <span className="twisty" />
        <span className="tree-name">All photographs</span>
        <span className="tree-count">{total.toLocaleString()}</span>
      </div>
      <div className="panel-title">Folders</div>
      {roots.map((n) => row(n, 0))}
    </div>
  );
}
