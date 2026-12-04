import type { Mode } from "../App";

/** Lightroom-style modules; Library covers the grid and its photo viewers. */
const MODULES: { label: string; mode: Mode; key: string; also?: Mode[] }[] = [
  { label: "Library", mode: "grid", key: "G", also: ["loupe", "compare", "survey", "cull"] },
  { label: "Develop", mode: "develop", key: "D" },
  { label: "Map", mode: "map", key: "M" },
  { label: "People", mode: "people", key: "O" },
];

/** Module buttons at the start of the top bar; the photo views need photos in the view. */
export function ModeSwitch({ mode, onMode, empty }: { mode: Mode; onMode: (m: Mode) => void; empty: boolean }) {
  return (
    <div className="fgroup seg modes">
      {MODULES.map((m) => (
        <button
          key={m.mode}
          className={`chip${m.mode === mode || m.also?.includes(mode) ? " on" : ""}`}
          disabled={empty && m.mode !== "grid" && m.mode !== "people"}
          title={`${m.label} (${m.key})`}
          onClick={() => onMode(m.mode)}
        >
          {m.label}
        </button>
      ))}
    </div>
  );
}
