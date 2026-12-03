import { useEffect, useRef, useState } from "react";
import { DEFAULT_MAP_STYLE } from "../api/client";
import type { Settings } from "../api/org";

export type MenuItem = { label: string; hint?: string; disabled?: boolean; danger?: boolean; onClick: () => void } | "sep";

/** Right-click menu at the pointer; closes on any outside click or Escape. */
export function Menu({ x, y, items, onClose }: { x: number; y: number; items: MenuItem[]; onClose: () => void }) {
  const ref = useRef<HTMLDivElement>(null);
  const [pos, setPos] = useState({ x, y });
  useEffect(() => {
    const r = ref.current!.getBoundingClientRect();
    setPos({ x: Math.min(x, innerWidth - r.width - 4), y: Math.min(y, innerHeight - r.height - 4) });
    const close = (e: Event) => !ref.current?.contains(e.target as Node) && onClose();
    const key = (e: KeyboardEvent) => e.key === "Escape" && (e.stopPropagation(), onClose());
    window.addEventListener("mousedown", close, true);
    window.addEventListener("keydown", key, true);
    return () => {
      window.removeEventListener("mousedown", close, true);
      window.removeEventListener("keydown", key, true);
    };
  }, [x, y]);
  return (
    <div className="menu" ref={ref} style={{ left: pos.x, top: pos.y }} onContextMenu={(e) => e.preventDefault()}>
      {items.map((it, i) =>
        it === "sep" ? (
          <div key={i} className="menu-sep" />
        ) : (
          <button
            key={i}
            className={`menu-item${it.danger ? " danger" : ""}`}
            disabled={it.disabled}
            onClick={() => {
              onClose();
              it.onClick();
            }}
          >
            <span>{it.label}</span>
            {it.hint && <span className="menu-hint">{it.hint}</span>}
          </button>
        ),
      )}
    </div>
  );
}

/** Modal frame: Escape cancels, keys never reach the grid or a viewer behind it. */
export function Modal({ title, children, onClose, wide, huge }: { title: string; children: React.ReactNode; onClose: () => void; wide?: boolean; huge?: boolean }) {
  return (
    <div className="modal-back" onMouseDown={onClose}>
      <div
        className={`modal${wide ? " wide" : ""}${huge ? " huge" : ""}`}
        role="dialog"
        onMouseDown={(e) => e.stopPropagation()}
        onKeyDown={(e) => {
          e.stopPropagation();
          if (e.key === "Escape") onClose();
        }}
      >
        <div className="modal-title">{title}</div>
        {children}
      </div>
    </div>
  );
}

export interface ConfirmSpec {
  title: string;
  body: React.ReactNode;
  confirm: string;
  danger?: boolean;
  onConfirm: () => void | Promise<void>;
}

/** In-page confirmation; the confirm button has focus so Enter confirms. */
export function Confirm({ spec, onClose }: { spec: ConfirmSpec; onClose: () => void }) {
  const [busy, setBusy] = useState(false);
  const [err, setErr] = useState("");
  return (
    <Modal title={spec.title} onClose={onClose}>
      <div className="modal-body">{spec.body}</div>
      {err && <div className="err modal-body">{err}</div>}
      <div className="modal-actions">
        <button onClick={onClose}>Cancel</button>
        <button
          autoFocus
          disabled={busy}
          className={spec.danger ? "danger" : "primary"}
          onClick={async () => {
            setBusy(true);
            try {
              await spec.onConfirm();
              onClose();
            } catch (e) {
              setErr(String((e as Error).message ?? e));
              setBusy(false);
            }
          }}
        >
          {spec.confirm}
        </button>
      </div>
    </Modal>
  );
}

export interface PathSpec {
  title: string;
  body: React.ReactNode;
  initial: string;
  /** Uses the Electron picker when there is one. */
  pick?: "folder" | "file";
  action: string;
  onSubmit: (path: string) => Promise<unknown>;
}

/** Asks for a folder or file path (with a Browse… button in the desktop app). */
export function PathPrompt({ spec, onClose }: { spec: PathSpec; onClose: () => void }) {
  const [path, setPath] = useState(spec.initial);
  const [err, setErr] = useState("");
  const browse = async () => {
    const nr = window.nr;
    if (!nr) return;
    const p = spec.pick === "file" ? await nr.pickFile?.() : (await nr.pickFolders())[0];
    if (p) setPath(p);
  };
  const submit = async () => {
    try {
      await spec.onSubmit(path.trim());
      onClose();
    } catch (e) {
      setErr(String((e as Error).message ?? e));
    }
  };
  return (
    <Modal title={spec.title} onClose={onClose}>
      <div className="modal-body">{spec.body}</div>
      <form
        className="modal-row"
        onSubmit={(e) => {
          e.preventDefault();
          submit();
        }}
      >
        <input autoFocus value={path} spellCheck={false} onChange={(e) => setPath(e.target.value)} />
        {window.nr && (
          <button type="button" onClick={browse}>
            Browse…
          </button>
        )}
      </form>
      {err && <div className="err modal-body">{err}</div>}
      <div className="modal-actions">
        <button onClick={onClose}>Cancel</button>
        <button className="primary" disabled={!path.trim()} onClick={submit}>
          {spec.action}
        </button>
      </div>
    </Modal>
  );
}

/** Catalog settings: sidecar auto-write and the map style. */
export function SettingsDialog({ settings, onSave, onClose, onLightroom }: { settings: Settings; onSave: (s: Partial<Settings>) => void; onClose: () => void; onLightroom: () => void }) {
  const shown = (s?: string) => (s && s !== DEFAULT_MAP_STYLE ? s : "");
  const [style, setStyle] = useState(shown(settings.map_style));
  useEffect(() => setStyle(shown(settings.map_style)), [settings.map_style]);
  const saveStyle = () => style.trim() !== shown(settings.map_style) && onSave({ map_style: style.trim() });
  return (
    <Modal title="Catalog settings" onClose={onClose}>
      <label className="setting">
        <input type="checkbox" checked={settings.xmp_write} onChange={(e) => onSave({ xmp_write: e.target.checked })} />
        <span>
          <b>Write .xmp sidecars automatically</b>
          <span className="dim">
            After every rating, reject, colour label or keyword change, Negative Room writes it to an .xmp file beside the photo, where Lightroom,
            darktable and digiKam can read it. Photos themselves are never changed.
          </span>
          {settings.xmp_env_off && <span className="err">Off for this session: NR_XMP_WRITE=0 is set, whatever this setting says.</span>}
        </span>
      </label>
      <label className="setting style-setting">
        <span>
          <b>Map style URL</b>
          <input
            type="url"
            value={style}
            placeholder={DEFAULT_MAP_STYLE}
            spellCheck={false}
            onChange={(e) => setStyle(e.target.value)}
            onBlur={saveStyle}
            onKeyDown={(e) => e.key === "Enter" && e.currentTarget.blur()}
          />
          <span className="dim">A MapLibre style for the map view (M). Leave it blank for the default, OpenFreeMap, which needs no key.</span>
        </span>
      </label>
      <div className="setting">
        <span>
          <b>Lightroom catalogs</b>
          <span className="dim">Bring ratings, picks, labels, keywords and collections over from Lightroom Classic catalogs, also ones made on another computer.</span>
          <span>
            <button onClick={() => (saveStyle(), onLightroom())}>Open Lightroom catalogs…</button>
          </span>
        </span>
      </div>
      <div className="modal-actions">
        <button className="primary" onClick={() => (saveStyle(), onClose())}>
          Done
        </button>
      </div>
    </Modal>
  );
}
