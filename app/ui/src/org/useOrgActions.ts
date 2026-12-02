import type { Filter, PhotoInfo, Root } from "../api/client";
import * as api from "../api/org";
import type { Album, AlbumKind, Keyword } from "../api/org";
import type { ConfirmSpec, PathSpec } from "./Dialogs";
import type { Pick } from "./KeywordField";
import { toggleAdds, type Chip } from "./keywords";
import type { SmartSpec } from "./SmartEditor";
import type { Org } from "./useOrg";
import { infosOf, SAMPLE } from "./useSelectionKeywords";

export interface ActionCtx {
  org: Org;
  filter: Filter;
  /** Refetches the view keeping focus and selection. */
  reload: () => void;
  reloadPlaces: () => void;
  /** Re-reads the selection's keywords for the chips. */
  bumpChips: () => void;
  foldAll: () => void;
  notice: (s: string) => void;
  error: (e: unknown) => void;
  confirm: (c: ConfirmSpec) => void;
  askPath: (p: PathSpec) => void;
}

const plural = (n: number, w: string) => `${n.toLocaleString()} ${w}${n === 1 ? "" : "s"}`;
const msg = (e: unknown) => String((e as Error)?.message ?? e);

/** Every keyword, album, stack and missing-file command, with its notices and refetches. */
export function orgActions(c: ActionCtx) {
  const { org } = c;
  const pathOf = (p: Pick) => (p.id !== undefined ? org.paths.get(p.id) ?? p.path : p.path);
  const afterKeywords = () => {
    org.refreshKeywords();
    c.bumpChips();
    if (c.filter.keywords || c.filter.text) c.reload();
  };

  const addKeyword = (ids: number[], p: Pick) =>
    ids.length &&
    api.tagPhotos(ids, [p.id ?? p.path]).then(() => {
      c.notice(`Added “${pathOf(p)}” to ${plural(ids.length, "photo")}`);
      afterKeywords();
    }, c.error);

  const removeKeyword = (ids: number[], id: number) =>
    ids.length &&
    api.tagPhotos(ids, [], [id]).then(() => {
      c.notice(`Removed “${org.paths.get(id) ?? id}” from ${plural(ids.length, "photo")}`);
      afterKeywords();
    }, c.error);

  const toggleKeyword = (ids: number[], p: Pick, chips: Chip[]) =>
    p.id !== undefined && !toggleAdds(chips, p.id, Math.min(ids.length, SAMPLE)) ? removeKeyword(ids, p.id) : addKeyword(ids, p);

  const deleteKeyword = (k: Keyword) =>
    c.confirm({
      title: `Delete keyword “${org.paths.get(k.id) ?? k.name}”?`,
      body: "It is removed from every photo, together with the keywords below it. This cannot be undone. Photos are not deleted.",
      confirm: "Delete keyword",
      danger: true,
      onConfirm: () => api.deleteKeyword(k.id).then(afterKeywords),
    });

  // Smart albums can name other albums, so any album change refetches an album view.
  const afterAlbums = (_album?: number) => {
    org.refreshAlbums();
    if (c.filter.album !== undefined) c.reload();
  };

  const addToAlbum = (a: Album, ids: number[]) =>
    ids.length &&
    api.albumPhotos(a.id, ids).then(() => {
      c.notice(`Added ${plural(ids.length, "photo")} to “${a.name}”`);
      afterAlbums(a.id);
    }, c.error);

  const removeFromAlbum = (a: Album, ids: number[]) =>
    ids.length &&
    api.albumPhotos(a.id, [], ids).then(() => {
      c.notice(`Removed ${plural(ids.length, "photo")} from “${a.name}”`);
      afterAlbums(a.id);
    }, c.error);

  const createAlbum = (kind: AlbumKind, name: string, parent: number | null) =>
    api.createAlbum(name, kind, parent).then(() => org.refreshAlbums(), (e) => c.error(msg(e)));

  const renameAlbum = (a: Album, name: string) => api.editAlbum(a.id, { name }).then(() => org.refreshAlbums(), (e) => c.error(msg(e)));

  const deleteAlbum = (a: Album, onGone: () => void) =>
    c.confirm({
      title: a.kind === "set" ? `Delete set “${a.name}”?` : `Delete ${a.kind === "smart" ? "smart album" : "album"} “${a.name}”?`,
      body:
        a.kind === "set"
          ? "The set and every album inside it go. No photo is deleted: they stay in your library and on disk."
          : `${a.kind === "smart" ? "Only the rules go" : `The ${plural(a.count, "photo")} in it stay in your library and on disk`}; no photo is deleted.`,
      confirm: a.kind === "set" ? "Delete set" : "Delete album",
      danger: true,
      onConfirm: () =>
        api.deleteAlbum(a.id).then(() => {
          onGone();
          org.refreshAlbums();
        }),
    });

  const saveSmart = (s: SmartSpec, name: string, filter: Filter) =>
    (s.album ? api.editAlbum(s.album.id, { name, spec: filter }) : api.createAlbum(name, "smart", s.parent, filter)).then(() =>
      afterAlbums(s.album?.id),
    );

  const afterStacks = (text: string) => {
    c.notice(text);
    c.foldAll();
    c.reload();
  };

  const stack = (ids: number[], top?: number) =>
    ids.length < 2
      ? c.notice("Select two or more photos to stack")
      : api.createStack(ids, top).then(() => afterStacks(`Stacked ${plural(ids.length, "photo")}`), (e) => c.error(msg(e)));

  const unstack = async (ids: number[], focusInfo: PhotoInfo | null) => {
    const stacks = new Set<number>();
    if (focusInfo?.stack && ids.includes(focusInfo.id)) stacks.add(focusInfo.stack.id);
    for (const p of await infosOf(ids.slice(0, SAMPLE))) if (p.stack) stacks.add(p.stack.id);
    if (!stacks.size) return c.notice("No stacks in the selection");
    await Promise.all([...stacks].map((s) => api.unstack(s))).catch(c.error);
    afterStacks(`Unstacked ${plural(stacks.size, "stack")}`);
  };

  const autoStack = (ids: number[], by: "burst" | "pair", where: string) =>
    api.autoStack(ids, by).then(
      (r) => afterStacks(r.ids.length ? `Made ${plural(r.ids.length, "stack")} of ${by === "burst" ? "bursts" : "RAW+JPEG pairs"} ${where}` : `No ${by === "burst" ? "bursts" : "RAW+JPEG pairs"} to stack ${where}`),
      c.error,
    );

  const afterFiles = () => {
    org.refreshMissing();
    c.reloadPlaces();
    c.reload();
  };

  const relinkRoot = (r: Root) =>
    c.askPath({
      title: "Relink folder",
      body: `Where is “${r.path}” now? Pick the folder at its new location (another drive letter or mount point); photos keep their marks, keywords and albums.`,
      initial: r.path,
      pick: "folder",
      action: "Relink",
      onSubmit: (p) => api.relinkRoot(r.id, p).then(afterFiles),
    });

  const locate = (id: number, info: PhotoInfo | undefined) =>
    c.askPath({
      title: `Locate ${info?.file_name ?? "photo"}`,
      body: `The file was at ${info?.path ?? "an unknown place"}. Choose where it is now; marks, keywords and albums stay with it.`,
      initial: info?.path ?? "",
      pick: "file",
      action: "Relink",
      onSubmit: (p) => api.relinkPhoto(id, p).then(afterFiles),
    });

  const forget = (ids: number[], after: () => void) =>
    c.confirm({
      title: `Forget ${plural(ids.length, "missing photo")}?`,
      body: "They are removed from the catalog with their marks, keywords and album places. Nothing on disk is touched. This cannot be undone.",
      confirm: "Forget",
      danger: true,
      onConfirm: () =>
        api.forgetMissing(ids).then((r) => {
          c.notice(`Forgot ${plural(r.removed.length, "photo")}`);
          after();
          afterFiles();
        }),
    });

  return { addKeyword, removeKeyword, toggleKeyword, deleteKeyword, addToAlbum, removeFromAlbum, createAlbum, renameAlbum, deleteAlbum, saveSmart, stack, unstack, autoStack, relinkRoot, locate, forget };
}

export type OrgActions = ReturnType<typeof orgActions>;
