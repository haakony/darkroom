import { useMemo, useState } from "react";
import type { Album, AlbumKind } from "../api/org";
import { Menu, type MenuItem } from "./Dialogs";

interface Node {
  a: Album;
  kids: Node[];
}

function buildTree(albums: Album[]): Node[] {
  const nodes = new Map(albums.map((a) => [a.id, { a, kids: [] as Node[] }]));
  const top: Node[] = [];
  for (const n of nodes.values()) {
    const p = n.a.parent != null ? nodes.get(n.a.parent) : undefined;
    (p ? p.kids : top).push(n);
  }
  // Sets first, then albums, each by name (the core already sorts by name).
  const order = (ns: Node[]) => {
    ns.sort((x, y) => Number(y.a.kind === "set") - Number(x.a.kind === "set"));
    ns.forEach((n) => order(n.kids));
  };
  order(top);
  return top;
}

const ICON: Record<AlbumKind, string> = { set: "▤", manual: "▣", smart: "⚙" };

/** What the panel asks App to do; App owns dialogs, the core calls and the view. */
export interface AlbumActions {
  onSelect: (a: Album) => void;
  onCreate: (kind: AlbumKind, name: string, parent: number | null) => void;
  onNewSmart: (parent: number | null) => void;
  onRename: (a: Album, name: string) => void;
  onDelete: (a: Album) => void;
  onEditSmart: (a: Album) => void;
  onTarget: (a: Album | null) => void;
  /** Photos dropped on a manual album. */
  onDrop: (a: Album) => void;
}

interface Props extends AlbumActions {
  albums: Album[];
  selected: number | undefined;
  target: number | null;
}

/** Albums in the left panel: sets as folders, manual and smart albums, "+" to add. */
export function AlbumsPanel(p: Props) {
  const { albums, selected, target } = p;
  const tree = useMemo(() => buildTree(albums), [albums]);
  const [closedSets, setClosedSets] = useState<Set<number>>(new Set());
  const [menu, setMenu] = useState<{ x: number; y: number; items: MenuItem[] } | null>(null);
  const [naming, setNaming] = useState<{ kind: AlbumKind; parent: number | null; album?: Album } | null>(null);
  const [name, setName] = useState("");
  const [over, setOver] = useState<number | null>(null);
  const isOpen = (a: Album) => !closedSets.has(a.id);

  const startNaming = (kind: AlbumKind, parent: number | null, album?: Album) => {
    setNaming({ kind, parent, album });
    setName(album?.name ?? "");
  };
  const plus = (e: React.MouseEvent, parent: number | null) =>
    setMenu({
      x: e.clientX,
      y: e.clientY,
      items: [
        { label: "New album", onClick: () => startNaming("manual", parent) },
        { label: "New smart album…", onClick: () => p.onNewSmart(parent) },
        { label: "New set", hint: "holds albums", onClick: () => startNaming("set", parent) },
      ],
    });
  const context = (e: React.MouseEvent, a: Album) => {
    e.preventDefault();
    const items: MenuItem[] = [];
    if (a.kind === "manual")
      items.push(
        target === a.id
          ? { label: "Clear target album", onClick: () => p.onTarget(null) }
          : { label: "Set as target album", hint: "Ctrl+B adds to it", onClick: () => p.onTarget(a) },
      );
    if (a.kind === "smart") items.push({ label: "Edit rules…", onClick: () => p.onEditSmart(a) });
    if (a.kind === "set") {
      items.push({ label: "New album in set", onClick: () => startNaming("manual", a.id) });
      items.push({ label: "New smart album in set…", onClick: () => p.onNewSmart(a.id) });
      items.push({ label: "New set in set", onClick: () => startNaming("set", a.id) });
    }
    items.push("sep", { label: "Rename…", onClick: () => startNaming(a.kind, a.parent, a) });
    items.push({ label: a.kind === "set" ? "Delete set…" : "Delete album…", danger: true, onClick: () => p.onDelete(a) });
    setMenu({ x: e.clientX, y: e.clientY, items });
  };

  const nameField = (depth: number) =>
    naming && (
      <form
        className="add-form"
        style={{ paddingLeft: 10 + depth * 14 }}
        onSubmit={(e) => {
          e.preventDefault();
          const n = name.trim();
          if (n) {
            if (naming.album) p.onRename(naming.album, n);
            else p.onCreate(naming.kind, n, naming.parent);
          }
          setNaming(null);
        }}
      >
        <input
          autoFocus
          value={name}
          placeholder={naming.album ? "Name" : naming.kind === "set" ? "New set name" : "New album name"}
          onChange={(e) => setName(e.target.value)}
          onKeyDown={(e) => {
            e.stopPropagation();
            if (e.key === "Escape") setNaming(null);
          }}
          onBlur={() => setNaming(null)}
        />
      </form>
    );

  const row = (n: Node, depth: number): React.ReactNode => {
    const a = n.a;
    const expanded = a.kind === "set" && isOpen(a);
    if (naming?.album?.id === a.id) return <div key={a.id}>{nameField(depth)}</div>;
    return (
      <div key={a.id}>
        <div
          className={`tree-row${selected === a.id ? " on" : ""}${over === a.id ? " drop" : ""}`}
          style={{ paddingLeft: 8 + depth * 14 }}
          onClick={() => p.onSelect(a)}
          onContextMenu={(e) => context(e, a)}
          onDragOver={(e) => {
            if (a.kind !== "manual" || !e.dataTransfer.types.includes("application/x-nr-photos")) return;
            e.preventDefault();
            e.dataTransfer.dropEffect = "copy";
            setOver(a.id);
          }}
          onDragLeave={() => setOver((o) => (o === a.id ? null : o))}
          onDrop={(e) => {
            e.preventDefault();
            setOver(null);
            if (a.kind === "manual") p.onDrop(a);
          }}
          title={a.kind === "smart" ? "Smart album: right-click to edit its rules" : a.kind === "manual" ? "Drop photos here to add them" : undefined}
        >
          <span
            className="twisty"
            onClick={(e) => {
              if (a.kind !== "set") return;
              e.stopPropagation();
              const next = new Set(closedSets);
              if (next.has(a.id)) next.delete(a.id);
              else next.add(a.id);
              setClosedSets(next);
            }}
          >
            {a.kind === "set" ? (expanded ? "▾" : "▸") : ""}
          </span>
          <span className={`album-ico ${a.kind}`}>{ICON[a.kind]}</span>
          <span className="tree-name">{a.name}</span>
          {target === a.id && (
            <span className="album-target" title="Target album: Ctrl+B adds the selection">
              ◎
            </span>
          )}
          <span className="tree-count">{a.count.toLocaleString()}</span>
        </div>
        {expanded && n.kids.map((k) => row(k, depth + 1))}
        {expanded && naming && !naming.album && naming.parent === a.id && nameField(depth + 1)}
      </div>
    );
  };

  return (
    <div className="tree albums">
      <div className="panel-title with-action">
        Albums
        <button className="add-folder" title="New album, smart album or set" onClick={(e) => plus(e, null)}>
          +
        </button>
      </div>
      {naming && !naming.album && naming.parent === null && nameField(0)}
      {tree.map((n) => row(n, 0))}
      {!albums.length && !naming && <div className="dim pad">No albums yet. Use + to make one, then drag photos onto it.</div>}
      {menu && <Menu {...menu} onClose={() => setMenu(null)} />}
    </div>
  );
}
