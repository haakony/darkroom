import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { fetchFolders, fetchPhoto, fetchRoots, fetchView, postHistory, type Changed, type Folder, type Root } from "./api/client";
import { createKeyword } from "./api/org";
import { LeftPanel } from "./LeftPanel";
import { Compare, Cull, Loupe, Survey } from "./loupe";
import { Develop } from "./develop";
import { ExportDialog, type ExportKind } from "./develop/ExportDialog";
import { LightroomDialog } from "./import";
import { MapView } from "./map";
import { ModeSwitch } from "./library/ModeSwitch";
import { FilterBar } from "./library/FilterBar";
import type { AnyLayout, LayoutKind } from "./library/geometry";
import { Grid } from "./library/Grid";
import { usePref } from "./library/prefs";
import { RightPanel } from "./library/RightPanel";
import { useCoreEvents } from "./library/useCoreEvents";
import { Confirm, Menu, PathPrompt, SettingsDialog, type ConfirmSpec, type MenuItem, type PathSpec } from "./org/Dialogs";
import { KeywordPanel } from "./org/KeywordField";
import { MissingList } from "./org/MissingList";
import { photoMenu } from "./org/photoMenu";
import { Palette, QuickBar } from "./org/QuickBar";
import { SmartEditor, type SmartSpec } from "./org/SmartEditor";
import { useOrg } from "./org/useOrg";
import { orgActions } from "./org/useOrgActions";
import { SAMPLE, useSelectionKeywords } from "./org/useSelectionKeywords";
import { PeopleView, usePeopleApp } from "./people";
import { StatusBar } from "./StatusBar";
import { useKeys } from "./useKeys";
import { useLibrary } from "./useLibrary";

export type Mode = "grid" | "loupe" | "compare" | "survey" | "cull" | "develop" | "map" | "people";
const VIEWERS = { loupe: Loupe, compare: Compare, survey: Survey, cull: Cull, develop: Develop, map: MapView };
type Dialog = { exportIds: number[]; format?: ExportKind } | { importLr: true } | { confirm: ConfirmSpec } | { path: PathSpec } | { smart: SmartSpec } | { settings: true } | { palette: true } | null;

let dragIds: number[] = [];

export function App() {
  const [folders, setFolders] = useState<Folder[]>([]);
  const [roots, setRoots] = useState<Root[]>([]);
  const [cellSize, setCellSize] = usePref("cellSize", 170);
  const [kind, setKind] = usePref<LayoutKind>("layout", "uniform");
  const [target, setTarget] = usePref<number | null>("targetAlbum", null);
  const [panels, setPanels] = useState(true);
  const [mode, setMode] = useState<Mode>("grid");
  const showPanels = panels && mode !== "develop";
  const [error, setError] = useState("");
  const [notice, setNotice] = useState("");
  const [xmpFail, setXmpFail] = useState("");
  const [chipTick, setChipTick] = useState(0);
  const [dialog, setDialog] = useState<Dialog>(null);
  const [menu, setMenu] = useState<{ x: number; y: number; items: MenuItem[] } | null>(null);
  const layout = useRef<AnyLayout | null>(null);
  const onLayout = useCallback((l: AnyLayout) => (layout.current = l), []);
  const pendingClear = useRef(-1);
  const onError = useCallback((e: unknown) => setError(String((e as Error)?.message ?? e)), []);
  const lib = useLibrary(mode !== "cull", onError);
  const { view, spec, focus, selection, setFocus, setSelection, info } = lib;
  const filter = spec.filter;
  const close = () => setDialog(null);
  const people = usePeopleApp(lib, setMode, setNotice);

  useEffect(() => {
    if (!notice) return;
    const t = setTimeout(() => setNotice(""), 3500);
    return () => clearTimeout(t);
  }, [notice]);

  const loadPlaces = useCallback(() => {
    fetchFolders().then(setFolders, onError);
    fetchRoots().then(setRoots, () => setRoots([]));
  }, []);
  useEffect(loadPlaces, [loadPlaces]);
  const rootFolder = useCallback((root: number) => folders.find((f) => f.parent == null && (f.root === root || roots.length === 1))?.id, [folders, roots]);
  const org = useOrg(roots, rootFolder, onError);
  const bumpChips = () => (setChipTick((t) => t + 1), lib.refreshInfo());

  const { jobs, thumbVer } = useCoreEvents(
    () => {
      lib.invalidateStacks();
      lib.reload();
      loadPlaces();
      org.refreshMissing();
      org.refreshKeywords();
      org.refreshAlbums();
      bumpChips();
    },
    (failed, reason) => setXmpFail(`Could not write ${failed} sidecar${failed === 1 ? "" : "s"}: ${reason}`),
  );

  const history = (which: "undo" | "redo") =>
    postHistory(which).then(({ kind: k, changed }) => {
      if (!changed) return setNotice(`Nothing to ${which}`);
      if (k === "people") return people.history(which);
      if (k === "marks") lib.patchAll(changed as Changed);
      else {
        lib.reload();
        if (k === "keywords") org.refreshKeywords();
        if (k === "album") org.refreshAlbums();
        bumpChips();
      }
      lib.bump();
      const n = changed.length;
      const what = ({ keywords: "keywords", album: "album change", edit: "edit", gps: "location", people: "people change" } as Record<string, string>)[k as string] ?? "marks";
      setNotice(`${which === "undo" ? "Undid" : "Redid"} ${what} on ${n.toLocaleString()} photo${n === 1 ? "" : "s"}`);
    }, onError);

  const targets = (): number[] => (selection.size ? [...selection] : view?.count ? [focus] : []);
  const ids = (idx: number[]) => (view ? idx.map((i) => view.ids[i]) : []);
  // Keywords go to the selection in the grid and to the photo shown in a viewer.
  const kwIds = useMemo(() => {
    if (!view?.count) return [];
    if (mode !== "grid" || !selection.size) return [view.ids[Math.min(focus, view.count - 1)]];
    return [...selection].map((i) => view.ids[i]);
  }, [view, selection, focus, mode]);
  const kw = useSelectionKeywords(kwIds, chipTick, org.paths);
  const kwTargets = Math.min(kwIds.length, SAMPLE);
  const albumOf = (id: number | null | undefined) => org.albums.find((a) => a.id === id);
  const quickIds = org.settings.quick_keywords ?? [];
  const act = orgActions({
    org,
    filter,
    reload: lib.reload,
    reloadPlaces: loadPlaces,
    bumpChips,
    foldAll: lib.foldAll,
    notice: setNotice,
    error: onError,
    confirm: (c) => setDialog({ confirm: c }),
    askPath: (p) => setDialog({ path: p }),
  });
  const toggleStack = (i: number) => lib.toggleStack(i).then((m) => m && setNotice(m), onError);
  const toggleKw = (id: number) => act.toggleKeyword(kwIds, { id, path: org.paths.get(id) ?? "" }, kw.chips);
  const addQuick = (id: number) => !quickIds.includes(id) && quickIds.length < 9 && org.saveSettings({ quick_keywords: [...quickIds, id] });
  const toTarget = (idx: number[]) => {
    const a = albumOf(target);
    if (a) act.addToAlbum(a, ids(idx));
    else setNotice("No target album: right-click an album and choose Set as target album");
  };

  useKeys({
    lib,
    mode,
    setMode,
    layout: layout.current,
    blocked: !!dialog || !!menu,
    targets,
    history,
    togglePanels: () => setPanels((p) => !p),
    setKind,
    palette: () => setDialog({ palette: true }),
    exportPhotos: () => setDialog({ exportIds: targets().map((i) => view!.ids[i]) }),
    importLr: () => setDialog({ importLr: true }),
    quick: (n) => (quickIds[n] !== undefined ? toggleKw(quickIds[n]) : setNotice(`No quick keyword ${n + 1}: use Edit on the quick keyword bar`)),
    stack: (un) => (un ? act.unstack(ids(targets()), info) : act.stack(ids(targets()), view?.ids[focus])),
    toTarget: () => toTarget(targets()),
    toggleStack,
  });

  const onPointer = (index: number, e: React.MouseEvent) => {
    pendingClear.current = -1;
    if (e.shiftKey) {
      const next = new Set(selection);
      for (let i = Math.min(focus, index); i <= Math.max(focus, index); i++) next.add(i);
      setSelection(next);
    } else if (e.ctrlKey || e.metaKey) {
      const next = new Set(selection);
      if (next.has(index)) next.delete(index);
      else next.add(index);
      setSelection(next);
    } else if (!selection.has(index)) setSelection(new Set());
    // A plain click on a selected photo may start a drag of the whole selection: clear on release.
    else if (e.detail < 2) pendingClear.current = index;
    setFocus(index);
  };

  const onContext = (index: number, e: React.MouseEvent) => {
    e.preventDefault();
    if (!view) return;
    const inSel = selection.has(index);
    if (!inSel) setSelection(new Set());
    setFocus(index);
    const idx = inSel ? [...selection] : [index];
    const id = view.ids[index];
    const band = lib.bands.find((b) => index >= b.start && index < b.end);
    const album = albumOf(filter.album);
    const scope = filter.folder ? "in this folder" : "in this view";
    const all = async (): Promise<[number[], string]> => {
      if (idx.length > 1) return [ids(idx), "in selection"];
      const v = await fetchView({ filter: { ...filter, collapse_stacks: false }, sort: "time", desc: true });
      return [Array.from(v.ids), scope];
    };
    const items = photoMenu({
      count: idx.length,
      stack: view.stack?.[band?.start ?? index] ?? 0,
      unfolded: !!band,
      missing: org.missing.has(id),
      target: albumOf(target),
      inAlbum: album?.kind === "manual" ? album : undefined,
      scope,
      canReveal: !!window.nr,
      keyword: () => setDialog({ palette: true }),
      addToTarget: () => toTarget(idx),
      removeFromAlbum: () => album && act.removeFromAlbum(album, ids(idx)),
      stackSel: () => act.stack(ids(idx), id),
      unstackSel: () => act.unstack(ids(idx), info),
      toggleStack: () => toggleStack(index),
      auto: (by) => all().then(([list, where]) => act.autoStack(list, by, where), onError),
      locate: () => fetchPhoto(id).then((p) => act.locate(id, p), onError),
      forget: () => act.forget(ids(idx).filter((x) => org.missing.has(x)), () => setSelection(new Set())),
      reveal: () => fetchPhoto(id).then((p) => window.nr?.reveal(p.path), onError),
      exportAs: (format) => setDialog({ exportIds: ids(idx), format }),
    });
    setMenu({ x: e.clientX, y: e.clientY, items });
  };

  const Viewer = mode === "grid" || mode === "people" ? null : VIEWERS[mode];
  const rootName = (id: number) => roots.find((r) => r.id === id)?.path.split(/[\\/]/).filter(Boolean).pop() ?? `folder ${id}`;
  const curAlbum = albumOf(filter.album);

  return (
    <div className={`app${showPanels ? "" : " bare"}${mode === "people" ? " people-mode" : ""}`}>
      {showPanels && (
        <LeftPanel
          spec={spec}
          setSpec={lib.setSpec}
          folders={folders}
          roots={roots}
          org={org}
          act={act}
          target={target}
          setTarget={setTarget}
          kwIds={kwIds}
          dragIds={() => dragIds}
          onAdded={loadPlaces}
          onSettings={() => setDialog({ settings: true })}
          onSmart={(s) => setDialog({ smart: s })}
          onMenu={setMenu}
          people={{ on: mode === "people", count: people.named, open: people.open }}
        />
      )}
      <main className="center">
        <FilterBar
          spec={spec}
          onSpec={lib.setSpec}
          onText={(text) => lib.setSpec((s) => ({ ...s, filter: { ...s.filter, text } }))}
          cellSize={cellSize}
          onCellSize={setCellSize}
          kind={kind}
          onKind={setKind}
          albumOrder={curAlbum?.kind === "manual"}
          onSaveSmart={() => setDialog({ smart: { parent: null, initial: filter } })}
          personName={people.chip}
          modes={<ModeSwitch mode={mode} onMode={setMode} empty={!view?.count} />}
        />
        {mode === "people" ? <PeopleView jobs={jobs} notice={setNotice} onError={onError} onShow={people.show} onOpenPhoto={people.openPhoto} onExit={() => setMode("grid")} /> : !view ? (
          <div className="empty">{error || "Loading library…"}</div>
        ) : Viewer && !lib.ready ? (
          <div className="empty">Unfolding stacks for culling…</div>
        ) : Viewer ? (
          <div className="viewer">
            <Viewer view={view} version={lib.version} focus={focus} selection={selection} onFocus={setFocus} onSelection={setSelection} onMark={lib.mark} onExit={() => setMode("grid")} spec={spec} onSpec={lib.setSpec} />
          </div>
        ) : filter.missing ? (
          <MissingList view={view} focus={focus} selection={selection} onPointer={onPointer} onLocate={(i, p) => act.locate(view.ids[i], p)} onForget={(idx) => act.forget(ids(idx), () => setSelection(new Set()))} />
        ) : (
          <Grid
            view={view}
            preserve={lib.preserve}
            version={lib.version}
            kind={kind}
            cellSize={cellSize}
            focus={focus}
            selection={selection}
            thumbVer={thumbVer}
            onPointer={onPointer}
            onOpen={(i) => (setFocus(i), setMode("loupe"))}
            onLayout={onLayout}
            bands={lib.bands}
            isMissing={org.missing.ids.length ? org.missing.has : undefined}
            onStack={toggleStack}
            onClick={(i) => (pendingClear.current === i && setSelection(new Set()), (pendingClear.current = -1))}
            onContext={onContext}
            onDragStart={(i, e) => {
              pendingClear.current = -1;
              dragIds = selection.has(i) ? ids([...selection]) : [view.ids[i]];
              e.dataTransfer.setData("application/x-nr-photos", String(dragIds.length));
              e.dataTransfer.effectAllowed = "copy";
            }}
          />
        )}
        <QuickBar ids={quickIds} paths={org.paths} chips={kw.chips} targets={kwTargets} onToggle={toggleKw} onChange={(q) => org.saveSettings({ quick_keywords: q })} onCreate={(p) => createKeyword(p).then((id) => (org.refreshKeywords(), id))} />
        <StatusBar
          count={view ? view.count : null}
          selected={selection.size}
          album={curAlbum}
          jobs={jobs}
          rootName={rootName}
          notice={notice}
          xmpFail={xmpFail}
          onXmpFail={() => setXmpFail("")}
          took={lib.took}
          error={error}
          onError={() => setError("")}
          onFaces={people.open}
        />
      </main>
      {showPanels && mode !== "people" && (
        <aside className="right">
          <RightPanel
            marks={view?.count ? view.info[Math.min(focus, view.count - 1)] : null}
            count={selection.size || 1}
            info={info}
            onMark={(change) => lib.mark(targets(), change)}
            xmpWrite={org.settings.xmp_write && !org.settings.xmp_env_off}
            onLocate={info ? () => act.locate(info.id, info) : undefined}
            onPerson={people.show}
            keywords={
              <KeywordPanel
                paths={org.paths}
                chips={kw.chips}
                targets={kwIds.length}
                sampled={kw.sampled}
                loading={kw.loading}
                onAdd={(p) => act.addKeyword(kwIds, p)}
                onRemove={(id) => act.removeKeyword(kwIds, id)}
                onQuick={addQuick}
              />
            }
          />
        </aside>
      )}
      {menu && <Menu {...menu} onClose={() => setMenu(null)} />}
      {dialog && "exportIds" in dialog && <ExportDialog ids={dialog.exportIds} format={dialog.format} onClose={close} />}
      {dialog && "importLr" in dialog && <LightroomDialog onClose={close} />}
      {dialog && "confirm" in dialog && <Confirm spec={dialog.confirm} onClose={close} />}
      {dialog && "path" in dialog && <PathPrompt spec={dialog.path} onClose={close} />}
      {dialog && "settings" in dialog && <SettingsDialog settings={org.settings} onSave={org.saveSettings} onClose={close} onLightroom={() => setDialog({ importLr: true })} />}
      {dialog && "smart" in dialog && <SmartEditor spec={dialog.smart} albums={org.albums} folders={folders} paths={org.paths} onSave={(name, f) => act.saveSmart(dialog.smart, name, f)} onClose={close} />}
      {dialog && "palette" in dialog && <Palette paths={org.paths} chips={kw.chips} targets={kwTargets} onToggle={(p) => act.toggleKeyword(kwIds, p, kw.chips)} onClose={close} />}
    </div>
  );
}
