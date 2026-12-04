import { useEffect, useRef, useState } from "react";
import type { Flag, SortKey, ViewSpec } from "../api/client";
import type { LayoutKind } from "./geometry";
import { LABEL_COLORS, LABELS } from "./marks";

interface Props {
  spec: ViewSpec;
  onSpec: (s: ViewSpec) => void;
  onText: (text: string | undefined) => void;
  cellSize: number;
  onCellSize: (n: number) => void;
  kind: LayoutKind;
  onKind: (k: LayoutKind) => void;
  /** The filter is a manual album, so its own order can be the sort. */
  albumOrder?: boolean;
  onSaveSmart?: () => void;
  /** Name for the "Person" chip while `filter.person` is set. */
  personName?: string;
  /** The module buttons, shown first. */
  modes?: React.ReactNode;
}

/** Search box feeding `Filter.text` 250 ms after the last keystroke; Escape clears it. */
function SearchBox({ onText }: { onText: Props["onText"] }) {
  const [value, setValue] = useState("");
  const first = useRef(true);
  useEffect(() => {
    if (first.current) return void (first.current = false);
    const t = setTimeout(() => onText(value.trim() || undefined), 250);
    return () => clearTimeout(t);
  }, [value]);
  return (
    <div className="search">
      <input
        id="search"
        type="search"
        placeholder="Search photos"
        title="Search file names, folders and camera models (Ctrl+F)"
        value={value}
        spellCheck={false}
        onChange={(e) => setValue(e.target.value)}
        onKeyDown={(e) => {
          if (e.key === "Escape") {
            setValue("");
            e.currentTarget.blur();
          } else if (e.key === "Enter") e.currentTarget.blur();
        }}
      />
    </div>
  );
}

const toggle = <T,>(list: T[] | undefined, v: T): T[] | undefined => {
  const next = list?.includes(v) ? list.filter((x) => x !== v) : [...(list ?? []), v];
  return next.length ? next : undefined;
};

export function FilterBar({ spec, onSpec, onText, cellSize, onCellSize, kind, onKind, albumOrder, onSaveSmart, personName, modes }: Props) {
  const f = spec.filter;
  const set = (patch: Partial<ViewSpec["filter"]>) => onSpec({ ...spec, filter: { ...f, ...patch } });
  const min = f.rating_min ?? 0;

  return (
    <div className="filterbar">
      {modes}
      <SearchBox onText={onText} />
      <div className="fgroup" title="Minimum rating">
        {[1, 2, 3, 4, 5].map((n) => (
          <button key={n} className={`star${n <= min ? " on" : ""}`} onClick={() => set({ rating_min: n === min ? undefined : n })}>
            ★
          </button>
        ))}
      </div>
      <div className="fgroup" title="Flags">
        {(["pick", "none", "reject"] as Flag[]).map((fl) => (
          <button key={fl} className={`chip${f.flags?.includes(fl) ? " on" : ""}`} title={fl === "none" ? "Unflagged" : fl === "pick" ? "Picked" : "Rejected"} onClick={() => set({ flags: toggle(f.flags, fl) })}>
            <span className="ico">{fl === "pick" ? "⚑" : fl === "reject" ? "✕" : "○"}</span>
            <span className="txt">{fl === "pick" ? "Picked" : fl === "reject" ? "Rejected" : "Unflagged"}</span>
          </button>
        ))}
      </div>
      <div className="fgroup" title="Colour labels">
        {[1, 2, 3, 4, 5].map((l) => (
          <button
            key={l}
            className={`swatch${f.labels?.includes(l) ? " on" : ""}`}
            style={{ background: LABEL_COLORS[l] }}
            title={LABELS[l]}
            onClick={() => set({ labels: toggle(f.labels, l) })}
          />
        ))}
      </div>
      {f.bbox && (
        <button className="chip on area-chip" title="Show photos from everywhere again" onClick={() => set({ bbox: undefined })}>
          <span className="ico">⌖</span>
          <span className="txt">Map area</span> ×
        </button>
      )}
      {f.person !== undefined && (
        <button className="chip on area-chip person-chip" title={`Only photos of ${personName ?? "this person"}: click to show everyone again`} onClick={() => set({ person: undefined })}>
          <span className="ico">☺</span>
          <span className="txt">Person: {personName ?? "…"}</span> ×
        </button>
      )}
      {onSaveSmart && (
        <button className="chip save-smart" onClick={onSaveSmart} title="Save the current filter as a smart album">
          <span className="ico">⚙</span>
          <span className="txt">Save as smart album</span>
        </button>
      )}
      <div className="spacer" />
      <label className="fgroup">
        <span className="txt">Sort</span>
        <select value={spec.sort} onChange={(e) => onSpec({ ...spec, sort: e.target.value as SortKey })}>
          {albumOrder && <option value="album">Album order</option>}
          <option value="time">Capture time</option>
          <option value="added">Added</option>
          <option value="name">File name</option>
          <option value="rating">Rating</option>
        </select>
        <button className="chip" onClick={() => onSpec({ ...spec, desc: !spec.desc })} title="Reverse order">
          {spec.desc ? "↓" : "↑"}
        </button>
      </label>
      <div className="fgroup seg" title="Layout (J)">
        <button className={`chip${kind === "uniform" ? " on" : ""}`} onClick={() => onKind("uniform")}>
          ▦<span className="txt"> Grid</span>
        </button>
        <button className={`chip${kind === "justified" ? " on" : ""}`} onClick={() => onKind("justified")}>
          ▤<span className="txt"> Rows</span>
        </button>
      </div>
      <label className="fgroup" title="Thumbnail size">
        <input type="range" min={80} max={420} value={cellSize} onChange={(e) => onCellSize(Number(e.target.value))} />
      </label>
    </div>
  );
}
