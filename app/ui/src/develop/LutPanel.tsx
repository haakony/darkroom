import { useState } from "react";
import type { Lut } from "./api";
import type { EditDoc, LutRef } from "./doc";
import { Section } from "./Panel";
import { Slider } from "./Slider";

interface Props {
  doc: EditDoc;
  luts: Lut[];
  setLut(lut: LutRef | null, label: string): void;
  /** Strength while dragging; saved by the debounce like any slider. */
  setStrength(v: number): void;
  onImport(path: string): Promise<void>;
  onDelete(lut: Lut): void;
}

/** LUT list, strength, input space and import (Electron file picker or a typed path). */
export function LutPanel({ doc, luts, setLut, setStrength, onImport, onDelete }: Props) {
  const [path, setPath] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const cur = doc.lut;
  const doImport = async (p: string) => {
    if (!p.trim()) return;
    setBusy(true);
    setError("");
    try {
      await onImport(p.trim());
      setPath("");
    } catch (e) {
      setError(String((e as Error).message ?? e).replace(/^\d+ /, ""));
    } finally {
      setBusy(false);
    }
  };
  const browse = async () => {
    const p = await window.nr?.pickFile?.();
    if (p) await doImport(p);
  };
  return (
    <Section title="LUT" extra={cur && <span className="dv-dim">{luts.find((l) => l.id === cur.id)?.name}</span>}>
      <div className="dv-lutlist">
        <button className={!cur ? "on" : ""} onClick={() => setLut(null, "LUT: none")}>
          None
        </button>
        {luts.map((l) => (
          <div key={l.id} className={`dv-lutrow${cur?.id === l.id ? " on" : ""}`}>
            <button onClick={() => setLut({ id: l.id, strength: cur?.strength ?? 1, space: cur?.space ?? "srgb" }, `LUT: ${l.name}`)}>
              {l.name}
              <span className="dv-dim">{l.kind === "builtin" ? "built-in" : `${l.kind} · ${l.size}`}</span>
            </button>
            {l.kind !== "builtin" && (
              <button className="dv-x" title="Remove from the catalog" onClick={() => onDelete(l)}>
                ×
              </button>
            )}
          </div>
        ))}
      </div>
      {cur && (
        <>
          <Slider
            label="Strength"
            value={Math.round(cur.strength * 100)}
            min={0}
            max={100}
            zero={100}
            onValue={(v) => setStrength(v / 100)}
            onReset={() => setStrength(1)}
          />
          <div className="dv-row">
            <span className="dv-dim">Input</span>
            <select value={cur.space ?? "srgb"} onChange={(e) => setLut({ ...cur, space: e.currentTarget.value as "srgb" | "linear" }, "LUT input space")}>
              <option value="srgb">sRGB (most looks)</option>
              <option value="linear">Linear</option>
            </select>
          </div>
        </>
      )}
      <div className="dv-row">
        <input
          className="dv-path"
          placeholder="/path/to/look.cube or HaldCLUT .png"
          value={path}
          onChange={(e) => setPath(e.currentTarget.value)}
          onKeyDown={(e) => e.key === "Enter" && doImport(path)}
        />
        {window.nr?.pickFile && (
          <button disabled={busy} onClick={browse}>
            Browse…
          </button>
        )}
        <button disabled={busy || !path.trim()} onClick={() => doImport(path)}>
          Import
        </button>
      </div>
      {error && <div className="dv-error">{error}</div>}
    </Section>
  );
}
