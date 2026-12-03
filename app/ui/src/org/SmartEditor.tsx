import { useEffect, useState } from "react";
import type { Filter, Flag, Folder } from "../api/client";
import { countMatching, type Album } from "../api/org";
import { LABEL_COLORS, LABELS } from "../library/marks";
import { usePeopleNames } from "../people/store";
import { Modal } from "./Dialogs";
import { KeywordInput, PathLabel } from "./KeywordField";
import { ADDABLE, filterToSmart, newRule, RULE_NAMES, smartToFilter, type Match, type Rule, type RuleKind } from "./smart";

export interface SmartSpec {
  /** The album being edited, or none for a new one. */
  album?: Album;
  parent: number | null;
  initial: Filter;
}

interface Props {
  spec: SmartSpec;
  albums: Album[];
  folders: Folder[];
  paths: Map<number, string>;
  onSave: (name: string, filter: Filter) => Promise<unknown>;
  onClose: () => void;
}

const FLAGS: [Flag, string][] = [
  ["pick", "⚑ Picked"],
  ["none", "Unflagged"],
  ["reject", "✕ Rejected"],
];
const toggle = <T,>(list: T[], v: T) => (list.includes(v) ? list.filter((x) => x !== v) : [...list, v]);

/** Folder options indented by depth, in tree order. */
function folderOptions(folders: Folder[]): [number, string][] {
  const kids = new Map<number | null, Folder[]>();
  for (const f of folders) kids.set(f.parent, [...(kids.get(f.parent) ?? []), f]);
  const out: [number, string][] = [];
  const walk = (p: number | null, d: number) =>
    (kids.get(p) ?? []).sort((a, b) => a.name.localeCompare(b.name)).forEach((f) => (out.push([f.id, `${"  ".repeat(d)}${f.name}`]), walk(f.id, d + 1)));
  walk(null, 0);
  return out;
}

/** Smart album rules with a live count, matched all together or any one of them. */
export function SmartEditor({ spec, albums, folders, paths, onSave, onClose }: Props) {
  const [name, setName] = useState(spec.album?.name ?? "");
  const [start] = useState(() => filterToSmart(spec.initial));
  const [match, setMatch] = useState<Match>(start.match);
  const [rules, setRules] = useState<Rule[]>(start.rules);
  const [count, setCount] = useState<number | null>(null);
  const [err, setErr] = useState("");
  const filter = smartToFilter(match, rules, start.kept);
  const key = JSON.stringify(filter);
  useEffect(() => {
    const ctl = new AbortController();
    setCount(null);
    const t = setTimeout(() => countMatching(filter, ctl.signal).then(setCount, () => {}), 250);
    return () => (clearTimeout(t), ctl.abort());
  }, [key]);

  const set = (i: number, r: Rule) => setRules(rules.map((x, j) => (j === i ? r : x)));
  const folderOpts = folderOptions(folders);
  const albumOpts = albums.filter((a) => a.id !== spec.album?.id);
  const personOpts = usePeopleNames().filter((x) => x.name !== null);
  // "Any" ORs one sub-filter per rule, so a kind may repeat (camera A or camera B).
  const unused = ADDABLE.filter((k) => match === "any" || !rules.some((r) => r.kind === k));
  const kwChips = (r: Extract<Rule, { ids: number[] }>, i: number) => (
    <>
      {r.ids.map((id) => (
        <span key={id} className="kw-chip">
          <PathLabel path={paths.get(id) ?? `#${id}`} />
          <button className="kw-x" onClick={() => set(i, { ...r, ids: r.ids.filter((x) => x !== id) })}>
            ×
          </button>
        </span>
      ))}
      <KeywordInput paths={paths} create={false} placeholder="keyword…" onPick={(p) => p.id && !r.ids.includes(p.id) && set(i, { ...r, ids: [...r.ids, p.id] })} />
    </>
  );

  const editor = (r: Rule, i: number) => {
    switch (r.kind) {
      case "rating":
        return (
          <>
            <select value={r.op} onChange={(e) => set(i, { ...r, op: e.target.value as typeof r.op })}>
              <option value="atLeast">is at least</option>
              <option value="atMost">is at most</option>
              <option value="exactly">is exactly</option>
              <option value="between">is between</option>
            </select>
            <Stars value={r.value} onChange={(v) => set(i, { ...r, value: v })} />
            {r.op === "between" && (
              <>
                <span className="dim">and</span>
                <Stars value={r.max ?? 5} onChange={(v) => set(i, { ...r, max: v })} />
              </>
            )}
          </>
        );
      case "flag":
        return FLAGS.map(([f, label]) => (
          <button key={f} className={`chip${r.values.includes(f) ? " on" : ""}`} onClick={() => set(i, { ...r, values: toggle(r.values, f) })}>
            {label}
          </button>
        ));
      case "label":
        return [0, 1, 2, 3, 4, 5].map((l) => (
          <button
            key={l}
            className={`swatch${r.values.includes(l) ? " on" : ""}${l ? "" : " none"}`}
            style={{ background: l ? LABEL_COLORS[l] : undefined }}
            title={l ? LABELS[l] : "No label"}
            onClick={() => set(i, { ...r, values: toggle(r.values, l) })}
          />
        ));
      case "keyword":
        return (
          <>
            <select value={r.mode} onChange={(e) => set(i, { ...r, mode: e.target.value as "any" | "all" })}>
              <option value="any">is any of</option>
              <option value="all">is all of</option>
            </select>
            {kwChips(r, i)}
          </>
        );
      case "keywordNot":
        return (
          <>
            <span className="dim">is none of</span>
            {kwChips(r, i)}
          </>
        );
      case "date":
        return (
          <>
            <span className="dim">from</span>
            <input type="date" value={r.from} onChange={(e) => set(i, { ...r, from: e.target.value })} />
            <span className="dim">to</span>
            <input type="date" value={r.to} onChange={(e) => set(i, { ...r, to: e.target.value })} />
          </>
        );
      case "camera":
        return (
          <>
            <span className="dim">contains</span>
            <input value={r.value} placeholder="e.g. X-T5 or iPhone" onChange={(e) => set(i, { ...r, value: e.target.value })} />
          </>
        );
      case "location":
        return (
          <select value={String(r.value)} onChange={(e) => set(i, { ...r, value: e.target.value === "true" })}>
            <option value="true">is set</option>
            <option value="false">is not set</option>
          </select>
        );
      case "person":
        return (
          <>
            <span className="dim">is</span>
            <select value={r.id} onChange={(e) => set(i, { ...r, id: Number(e.target.value) })}>
              {!personOpts.some((x) => x.id === r.id) && <option value={r.id}>{r.id ? `Unnamed group #${r.id}` : "Nobody named yet"}</option>}
              {personOpts.map((x) => (
                <option key={x.id} value={x.id}>
                  {x.name}
                </option>
              ))}
            </select>
          </>
        );
      case "area":
        return <span className="dim">inside {r.bbox.map((v) => v.toFixed(3)).join(", ")} (west, south, east, north)</span>;
      case "folder":
        return (
          <>
            <span className="dim">is</span>
            <select value={r.id} onChange={(e) => set(i, { ...r, id: Number(e.target.value) })}>
              {folderOpts.map(([id, n]) => (
                <option key={id} value={id}>
                  {n}
                </option>
              ))}
            </select>
            <label className="dim">
              <input type="checkbox" checked={r.recursive} onChange={(e) => set(i, { ...r, recursive: e.target.checked })} /> with subfolders
            </label>
          </>
        );
      case "album":
        return (
          <>
            <span className="dim">is in</span>
            <select value={r.id} onChange={(e) => set(i, { ...r, id: Number(e.target.value) })}>
              {albumOpts.map((a) => (
                <option key={a.id} value={a.id}>
                  {a.name}
                </option>
              ))}
            </select>
          </>
        );
      case "text":
        return (
          <>
            <span className="dim">contains</span>
            <input value={r.value} placeholder="file name, folder, camera or keyword" onChange={(e) => set(i, { ...r, value: e.target.value })} />
          </>
        );
      case "missing":
        return (
          <select value={String(r.value)} onChange={(e) => set(i, { ...r, value: e.target.value === "true" })}>
            <option value="true">is missing</option>
            <option value="false">is present</option>
          </select>
        );
    }
  };

  return (
    <Modal title={spec.album ? `Edit smart album` : "New smart album"} onClose={onClose} wide>
      <div className="modal-row">
        <input autoFocus value={name} placeholder="Smart album name" onChange={(e) => setName(e.target.value)} />
      </div>
      <div className="modal-row dim">
        Photos matching
        <select value={match} onChange={(e) => setMatch(e.target.value as Match)}>
          <option value="all">all</option>
          <option value="any">any</option>
        </select>
        of these rules:
      </div>
      <div className="rules">
        {rules.map((r, i) => (
          <div key={`${r.kind}-${i}`} className="rule">
            <span className="rule-name">{RULE_NAMES[r.kind]}</span>
            <div className="rule-edit">{editor(r, i)}</div>
            <button className="kw-x" title="Remove rule" onClick={() => setRules(rules.filter((_, j) => j !== i))}>
              ×
            </button>
          </div>
        ))}
        {!rules.length && <div className="dim rule">No rules: every photo matches.</div>}
        {Object.keys(start.kept).length > 0 && <div className="dim rule">Plus conditions this editor can't show; they are kept as they are.</div>}
      </div>
      <div className="modal-row">
        <select
          value=""
          disabled={!unused.length}
          onChange={(e) => e.target.value && setRules([...rules, newRule(e.target.value as RuleKind, folderOpts[0]?.[0], albumOpts[0]?.id, personOpts[0]?.id)])}
        >
          <option value="">+ Add rule…</option>
          {unused.map((k) => (
            <option key={k} value={k}>
              {RULE_NAMES[k]}
            </option>
          ))}
        </select>
        <span className="spacer" />
        <span className="live-count">{count === null ? "Counting…" : `${count.toLocaleString()} photo${count === 1 ? "" : "s"} match`}</span>
      </div>
      {err && <div className="err modal-body">{err}</div>}
      <div className="modal-actions">
        <button onClick={onClose}>Cancel</button>
        <button
          className="primary"
          disabled={!name.trim()}
          onClick={() => onSave(name.trim(), filter).then(onClose, (e) => setErr(String((e as Error).message ?? e)))}
        >
          {spec.album ? "Save" : "Create"}
        </button>
      </div>
    </Modal>
  );
}

function Stars({ value, onChange }: { value: number; onChange: (v: number) => void }) {
  return (
    <span className="rule-stars">
      {[1, 2, 3, 4, 5].map((n) => (
        <button key={n} className={`star${n <= value ? " on" : ""}`} onClick={() => onChange(n === value ? 0 : n)}>
          ★
        </button>
      ))}
    </span>
  );
}
