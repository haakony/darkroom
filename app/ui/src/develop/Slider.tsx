import { useEffect, useState } from "react";

interface Props {
  label: string;
  value: number;
  min: number;
  max: number;
  step?: number;
  /** Default value: a double-click on the label goes back to it. */
  zero?: number;
  digits?: number;
  /** CSS background for the track (white balance, HSL hues). */
  track?: string;
  onValue(v: number): void;
  onReset(): void;
}

/** Lightroom-style slider: label (double-click resets), range, and a typed value. */
export function Slider({ label, value, min, max, step = 1, zero = 0, digits = 0, track, onValue, onReset }: Props) {
  const text = (v: number) => (v > 0 && min < 0 ? "+" : "") + v.toFixed(digits);
  const [typed, setTyped] = useState<string | null>(null);
  useEffect(() => setTyped(null), [value]);
  const commit = () => {
    if (typed === null) return;
    const v = Number(typed.replace(",", "."));
    if (Number.isFinite(v)) onValue(Math.min(max, Math.max(min, v)));
    setTyped(null);
  };
  const changed = Math.abs(value - zero) > 1e-9;
  return (
    <div className={`dv-slider${changed ? " changed" : ""}`}>
      <label onDoubleClick={onReset} title="Double-click to reset">
        {label}
      </label>
      <input
        type="range"
        min={min}
        max={max}
        step={step}
        value={value}
        style={track ? ({ "--dv-track": track } as React.CSSProperties) : undefined}
        onChange={(e) => onValue(Number(e.currentTarget.value))}
        onPointerUp={(e) => e.currentTarget.blur()}
        onDoubleClick={onReset}
      />
      <input
        className="dv-num"
        value={typed ?? text(value)}
        onChange={(e) => setTyped(e.currentTarget.value)}
        onBlur={commit}
        onKeyDown={(e) => {
          if (e.key === "Enter") commit();
          if (e.key === "Escape") setTyped(null);
          if (e.key === "Enter" || e.key === "Escape") e.currentTarget.blur();
        }}
      />
    </div>
  );
}
