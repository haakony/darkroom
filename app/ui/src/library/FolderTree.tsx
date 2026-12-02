import { useMemo, useState } from "react";
import { addRoot, type Folder, type Root } from "../api/client";

interface Props {
  folders: Folder[];
  roots: Root[];
  total: number;
  selected: number | undefined;
  onSelect: (id: number | undefined) => void;
  onAdded: () => void;
}

interface Node {
  f: Folder;
  kids: Node[];
  total: number;
}

interface Group {
  root: Root | null;
  /** The root's own folder (empty name), when the core has one. */
  self: Node | null;
  nodes: Node[];
}

const baseName = (p: string) => p.replace(/[\\/]+$/, "").split(/[\\/]/).pop() || p;

function buildGroups(folders: Folder[], roots: Root[]): Group[] {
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
  const single = roots.length === 1 ? roots[0] : null;
  const groups = new Map<number | null, Group>(roots.map((r) => [r.id, { root: r, self: null, nodes: [] }]));
  for (const n of top) {
    const key = n.f.root ?? single?.id ?? null;
    let g = groups.get(key);
    if (!g) groups.set(key, (g = { root: null, self: null, nodes: [] }));
    // The root's own folder is top-level and named like the root (older cores sent it unnamed).
    const isSelf = !n.f.name || (g.root !== null && n.f.name === baseName(g.root.path));
    if (isSelf && !g.self) {
      g.self = n;
      g.nodes.push(...n.kids);
    } else g.nodes.push(n);
  }
  return [...groups.values()];
}

export function FolderTree({ folders, roots, total, selected, onSelect, onAdded }: Props) {
  const [open, setOpen] = useState<Set<number>>(new Set());
  const [adding, setAdding] = useState(false);
  const [path, setPath] = useState("");
  const [msg, setMsg] = useState("");
  const groups = useMemo(() => buildGroups(folders, roots), [folders, roots]);

  const add = async (paths: string[]) => {
    setMsg("");
    for (const p of paths.map((x) => x.trim()).filter(Boolean)) {
      try {
        await addRoot(p);
      } catch (e) {
        setMsg(String((e as Error).message ?? e));
        return;
      }
    }
    setAdding(false);
    setPath("");
    onAdded();
  };
  const onAdd = async () => {
    if (window.nr) add(await window.nr.pickFolders());
    else setAdding(!adding);
  };

  const row = (n: Node, depth: number): React.ReactNode => {
    const isOpen = open.has(n.f.id);
    return (
      <div key={n.f.id}>
        <div className={`tree-row${selected === n.f.id ? " on" : ""}`} style={{ paddingLeft: 8 + depth * 14 }} onClick={() => onSelect(n.f.id)}>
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
      <div className="panel-title with-action">
        Folders
        <button className="add-folder" onClick={onAdd} title="Add a folder (read-only)">
          + Add folder
        </button>
      </div>
      {adding && (
        <form
          className="add-form"
          onSubmit={(e) => {
            e.preventDefault();
            add([path]);
          }}
        >
          <input autoFocus value={path} placeholder="/path/to/photos" onChange={(e) => setPath(e.target.value)} onKeyDown={(e) => e.key === "Escape" && setAdding(false)} />
          <button type="submit">Add</button>
        </form>
      )}
      {msg && <div className="add-msg err">{msg}</div>}
      {groups.map((g, i) => (
        <div key={g.root?.id ?? `g${i}`} className="root-group">
          {g.root && (
            <div
              className={`root-head${g.self && selected === g.self.f.id ? " on" : ""}`}
              title={g.root.path}
              onClick={() => g.self && onSelect(g.self.f.id)}
            >
              <span className="tree-name">{baseName(g.root.path)}</span>
              <span className="tree-count">{(g.self?.total ?? g.root.photos).toLocaleString()}</span>
            </div>
          )}
          {g.nodes.map((n) => row(n, 0))}
        </div>
      ))}
    </div>
  );
}
