import { useState } from "react";
import { thumbUrl, type FolderChoices, type ImportFolder } from "../api/client";
import { folderRow, shortPath } from "./summary";

/** One row per Lightroom folder: where its photos turned up, four of them, and Choose / Skip. */
export function Folders({ folders, choices, onChoose }: { folders: ImportFolder[]; choices: FolderChoices; onChoose: (lr: string, to: string | null | undefined) => void }) {
  const [editing, setEditing] = useState<string | null>(null);
  if (!folders.length) return <div className="dim">No folders in this catalog.</div>;
  return (
    <div className="lr-folders">
      {folders.map((f) => {
        const r = folderRow(f, choices);
        return (
          <div key={f.lr} className={`lr-folder${r.warn ? " warn" : ""}${r.choice === null ? " skipped" : ""}`}>
            <div className="lr-from mono" title={f.lr}>
              {shortPath(f.lr, 60)}
            </div>
            <div className="lr-to">
              <div className="lr-where" title={r.text}>
                {r.text}
              </div>
              <div className="im-bar lr-meter">
                <div style={{ width: `${r.pct}%` }} />
              </div>
              <div className="lr-thumbs">
                {f.sample.map((id) => (
                  <img key={id} src={thumbUrl(id)} alt="" />
                ))}
              </div>
            </div>
            <div className="lr-count">
              {f.found.toLocaleString()} / {f.images.toLocaleString()}
              <div className="dim">{f.rated.toLocaleString()} ★</div>
            </div>
            <div className="lr-acts">
              <button onClick={() => setEditing(editing === f.lr ? null : f.lr)}>Choose…</button>
              {r.choice === null ? <button onClick={() => onChoose(f.lr, undefined)}>Include</button> : <button onClick={() => onChoose(f.lr, null)}>Skip</button>}
              {typeof r.choice === "string" && <button onClick={() => onChoose(f.lr, undefined)}>Automatic</button>}
            </div>
            {editing === f.lr && (
              <ChooseFolder
                initial={typeof r.choice === "string" ? r.choice : (f.to ?? "")}
                onDone={(to) => {
                  setEditing(null);
                  if (to) onChoose(f.lr, to);
                }}
              />
            )}
          </div>
        );
      })}
    </div>
  );
}

/** A folder path typed in or picked with the system dialog. */
function ChooseFolder({ initial, onDone }: { initial: string; onDone: (to: string | null) => void }) {
  const [path, setPath] = useState(initial);
  const browse = () => window.nr?.pickFolders().then((p) => p[0] && setPath(p[0]));
  return (
    <div className="lr-choose modal-row">
      <input
        autoFocus
        value={path}
        spellCheck={false}
        placeholder="Folder on this computer where these photos are"
        onChange={(e) => setPath(e.target.value)}
        onKeyDown={(e) => {
          if (e.key === "Enter" && path.trim()) onDone(path.trim());
          if (e.key === "Escape") (e.stopPropagation(), onDone(null));
        }}
      />
      {window.nr && <button onClick={browse}>Browse…</button>}
      <button className="primary" disabled={!path.trim()} onClick={() => onDone(path.trim())}>
        Use
      </button>
      <button onClick={() => onDone(null)}>Cancel</button>
    </div>
  );
}
