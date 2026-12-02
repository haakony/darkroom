import type { Flag, SortKey, ViewSpec } from "../api/client";
import { LABEL_COLORS, LABELS } from "./marks";

interface Props {
  spec: ViewSpec;
  onSpec: (s: ViewSpec) => void;
  cellSize: number;
  onCellSize: (n: number) => void;
}

const toggle = <T,>(list: T[] | undefined, v: T): T[] | undefined => {
  const next = list?.includes(v) ? list.filter((x) => x !== v) : [...(list ?? []), v];
  return next.length ? next : undefined;
};

export function FilterBar({ spec, onSpec, cellSize, onCellSize }: Props) {
  const f = spec.filter;
  const set = (patch: Partial<ViewSpec["filter"]>) => onSpec({ ...spec, filter: { ...f, ...patch } });
  const min = f.rating_min ?? 0;

  return (
    <div className="filterbar">
      <div className="fgroup" title="Minimum rating">
        {[1, 2, 3, 4, 5].map((n) => (
          <button key={n} className={`star${n <= min ? " on" : ""}`} onClick={() => set({ rating_min: n === min ? undefined : n })}>
            ★
          </button>
        ))}
      </div>
      <div className="fgroup" title="Flags">
        {(["pick", "none", "reject"] as Flag[]).map((fl) => (
          <button key={fl} className={`chip${f.flags?.includes(fl) ? " on" : ""}`} onClick={() => set({ flags: toggle(f.flags, fl) })}>
            {fl === "pick" ? "⚑ Picked" : fl === "reject" ? "✕ Rejected" : "Unflagged"}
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
      <div className="spacer" />
      <label className="fgroup">
        Sort
        <select value={spec.sort} onChange={(e) => onSpec({ ...spec, sort: e.target.value as SortKey })}>
          <option value="time">Capture time</option>
          <option value="added">Added</option>
          <option value="name">File name</option>
          <option value="rating">Rating</option>
        </select>
        <button className="chip" onClick={() => onSpec({ ...spec, desc: !spec.desc })} title="Reverse order">
          {spec.desc ? "↓" : "↑"}
        </button>
      </label>
      <label className="fgroup" title="Thumbnail size">
        <input type="range" min={80} max={420} value={cellSize} onChange={(e) => onCellSize(Number(e.target.value))} />
      </label>
    </div>
  );
}
