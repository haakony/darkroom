import type { Folder, Root, ViewSpec } from "./api/client";
import type { Album } from "./api/org";
import { FolderTree } from "./library/FolderTree";
import { AlbumsPanel } from "./org/AlbumsPanel";
import type { MenuItem } from "./org/Dialogs";
import { KeywordTree } from "./org/KeywordTree";
import type { SmartSpec } from "./org/SmartEditor";
import type { Org } from "./org/useOrg";
import type { OrgActions } from "./org/useOrgActions";

interface Props {
  spec: ViewSpec;
  setSpec: (f: (s: ViewSpec) => ViewSpec) => void;
  folders: Folder[];
  roots: Root[];
  org: Org;
  act: OrgActions;
  target: number | null;
  setTarget: (id: number | null) => void;
  /** Photos the keyword commands apply to. */
  kwIds: number[];
  dragIds: () => number[];
  onAdded: () => void;
  onSettings: () => void;
  onSmart: (s: SmartSpec) => void;
  onMenu: (m: { x: number; y: number; items: MenuItem[] }) => void;
  /** The People view: whether it is open, named people, and how to open it. */
  people?: { on: boolean; count: number; open: () => void };
}

/** Library sources (all, missing, people, folders, albums) and the keyword filter tree. */
export function LeftPanel(p: Props) {
  const { spec, setSpec, org, act, target } = p;
  const filter = spec.filter;
  const quick = org.settings.quick_keywords ?? [];
  // Folder, album and missing are one source at a time; "album" sort only makes sense in an album.
  const source = (patch: Partial<ViewSpec["filter"]>, sort?: ViewSpec["sort"]) =>
    setSpec((s) => ({
      ...s,
      filter: { ...s.filter, folder: undefined, album: undefined, missing: undefined, ...patch },
      sort: sort ?? (s.sort === "album" ? "time" : s.sort),
    }));
  const total = p.folders.reduce((a, f) => a + f.count, 0);
  const onDelete = (a: Album) =>
    act.deleteAlbum(a, () => {
      if (filter.album === a.id) source({});
      if (target === a.id) p.setTarget(null);
    });
  return (
    <aside className="left">
      <FolderTree
        folders={p.folders}
        roots={p.roots}
        total={total}
        selected={filter.folder}
        allOn={filter.folder === undefined && filter.album === undefined && !filter.missing && !p.people?.on}
        onSelect={(folder) => source({ folder })}
        onAdded={p.onAdded}
        missingCount={org.missing.ids.length}
        missingOn={!!filter.missing}
        onMissing={() => source({ missing: true })}
        missingPerRoot={org.missing.perRoot}
        onRelink={act.relinkRoot}
        onSettings={p.onSettings}
        libraryRows={
          p.people && (
            <div className={`tree-row${p.people.on ? " on" : ""}`} onClick={p.people.open} title="Name and correct the people found in your photos (O)">
              <span className="twisty" />
              <span className="tree-name">☺ People</span>
              <span className="tree-count">{p.people.count ? p.people.count.toLocaleString() : ""}</span>
            </div>
          )
        }
      />
      <AlbumsPanel
        albums={org.albums}
        selected={filter.album}
        target={target}
        onSelect={(a) => source({ album: a.id }, a.kind === "manual" ? "album" : undefined)}
        onCreate={act.createAlbum}
        onNewSmart={(parent) => p.onSmart({ parent, initial: {} })}
        onRename={act.renameAlbum}
        onDelete={onDelete}
        onEditSmart={(a) => p.onSmart({ album: a, parent: a.parent, initial: a.spec ?? {} })}
        onTarget={(a) => p.setTarget(a?.id ?? null)}
        onDrop={(a) => act.addToAlbum(a, p.dragIds())}
      />
      <KeywordTree
        keywords={org.keywords}
        selected={filter.keywords}
        mode={filter.keywords_mode ?? "any"}
        onChange={(keywords, m) =>
          setSpec((s) => ({ ...s, filter: { ...s.filter, keywords, keywords_mode: keywords && m === "all" ? "all" : undefined } }))
        }
        onContext={(k, e) =>
          p.onMenu({
            x: e.clientX,
            y: e.clientY,
            items: [
              {
                label: "Add to quick keywords",
                disabled: quick.includes(k.id) || quick.length >= 9,
                onClick: () => org.saveSettings({ quick_keywords: [...quick, k.id] }),
              },
              {
                label: p.kwIds.length > 1 ? `Add to ${p.kwIds.length.toLocaleString()} photos` : "Add to photo",
                disabled: !p.kwIds.length,
                onClick: () => act.addKeyword(p.kwIds, { id: k.id, path: "" }),
              },
              "sep",
              { label: "Delete keyword…", danger: true, onClick: () => act.deleteKeyword(k) },
            ],
          })
        }
      />
    </aside>
  );
}
