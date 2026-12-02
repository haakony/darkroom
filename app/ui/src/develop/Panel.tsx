import { useState, type ReactNode } from "react";
import { Curve } from "./Curve";
import { BANDS, defaultAt, getAt, type EditDoc, type Point } from "./doc";
import { clipping, histogramMax, histogramPath } from "./histogram";
import { Slider } from "./Slider";

export interface PanelActions {
  doc: EditDoc;
  /** One slider moved (a drag sends many). */
  set(path: string, value: number): void;
  reset(path: string): void;
  setCurve(points: Point[]): void;
}

const prefKey = (t: string) => `nr.dev.section.${t}`;
function readOpen(title: string): boolean {
  try {
    return localStorage.getItem(prefKey(title)) !== "0";
  } catch {
    return true;
  }
}

/** A collapsible panel section; open or closed is remembered per section. */
export function Section({ title, children, extra }: { title: string; children: ReactNode; extra?: ReactNode }) {
  const [open, setOpen] = useState(() => readOpen(title));
  const toggle = () => {
    setOpen(!open);
    try {
      localStorage.setItem(prefKey(title), open ? "0" : "1");
    } catch {
      /* preferences are optional */
    }
  };
  return (
    <section className={`dv-section${open ? "" : " closed"}`}>
      <header onClick={toggle}>
        <span className="dv-caret">{open ? "▾" : "▸"}</span>
        {title}
        <span className="dv-spacer" />
        {extra}
      </header>
      {open && <div className="dv-section-body">{children}</div>}
    </section>
  );
}

type Def = [label: string, path: string, min: number, max: number, step?: number, digits?: number, track?: string];
const sl = (a: PanelActions, [label, path, min, max, step, digits, track]: Def) => (
  <Slider
    key={path}
    label={label}
    value={getAt(a.doc, path)}
    min={min}
    max={max}
    step={step}
    digits={digits}
    zero={defaultAt(path)}
    track={track}
    onValue={(v) => a.set(path, v)}
    onReset={() => a.reset(path)}
  />
);

const WB: Def[] = [
  ["Temp", "wb.temp", -100, 100, 1, 0, "linear-gradient(90deg,#3d6fd6,#d8d8d8,#e0b23a)"],
  ["Tint", "wb.tint", -100, 100, 1, 0, "linear-gradient(90deg,#3fae4c,#d8d8d8,#c34fc1)"],
];
const TONE: Def[] = [
  ["Exposure", "exposure", -5, 5, 0.01, 2],
  ["Contrast", "contrast", -100, 100],
  ["Highlights", "highlights", -100, 100],
  ["Shadows", "shadows", -100, 100],
  ["Whites", "whites", -100, 100],
  ["Blacks", "blacks", -100, 100],
];
const PRESENCE: Def[] = [
  ["Vibrance", "vibrance", -100, 100],
  ["Saturation", "saturation", -100, 100],
];
const HUES = ["#e04646", "#e88a35", "#e3d03c", "#4fbf4f", "#3fc6c6", "#4677e0", "#9257de", "#d84cb6"];

export function Basic(a: PanelActions) {
  return (
    <Section title="Basic">
      <div className="dv-group">White balance</div>
      {WB.map((d) => sl(a, d))}
      <div className="dv-group">Tone</div>
      {TONE.map((d) => sl(a, d))}
      <div className="dv-group">Presence</div>
      {PRESENCE.map((d) => sl(a, d))}
    </Section>
  );
}

export function ToneCurve(a: PanelActions & { hist: number[][] | null }) {
  const luma = a.hist ? a.hist[0].map((_, i) => (a.hist![0][i] + a.hist![1][i] + a.hist![2][i]) / 3) : null;
  return (
    <Section title="Tone curve">
      <Curve points={a.doc.curve} hist={luma} onChange={a.setCurve} onReset={() => a.setCurve([[0, 0], [1, 1]])} />
    </Section>
  );
}

const TABS = [
  ["hue", "Hue"],
  ["sat", "Saturation"],
  ["lum", "Luminance"],
] as const;

export function Hsl(a: PanelActions) {
  const [tab, setTab] = useState<(typeof TABS)[number][0]>("hue");
  const track = (i: number) =>
    tab === "hue"
      ? `linear-gradient(90deg,${HUES[(i + 7) % 8]},${HUES[i]},${HUES[(i + 1) % 8]})`
      : tab === "sat"
        ? `linear-gradient(90deg,#8a8a8a,${HUES[i]})`
        : `linear-gradient(90deg,#111,${HUES[i]},#fff)`;
  return (
    <Section title="HSL">
      <div className="dv-tabs">
        {TABS.map(([k, label]) => (
          <button key={k} className={tab === k ? "on" : ""} onClick={() => setTab(k)}>
            {label}
          </button>
        ))}
      </div>
      {BANDS.map((b, i) => sl(a, [b, `hsl.${tab}.${i}`, -100, 100, 1, 0, track(i)]))}
    </Section>
  );
}

export function Detail(a: PanelActions) {
  return (
    <Section title="Detail">
      <div className="dv-group">Sharpening</div>
      {sl(a, ["Amount", "sharpen.amount", 0, 150])}
      {sl(a, ["Radius", "sharpen.radius", 0.5, 3, 0.1, 1])}
      <div className="dv-group">Noise reduction</div>
      {sl(a, ["Luminance", "nr.luma", 0, 100])}
      {sl(a, ["Colour", "nr.color", 0, 100])}
    </Section>
  );
}

/** RGB histogram of the latest render, with clipping marks. */
export function Histogram({ hist, label }: { hist: number[][] | null; label: string }) {
  const W = 256;
  const H = 96;
  const max = hist ? histogramMax(hist) : 1;
  const clip = hist ? clipping(hist, max) : { shadows: false, highlights: false };
  return (
    <div className="dv-hist">
      <svg viewBox={`0 0 ${W} ${H}`} preserveAspectRatio="none">
        {hist?.map((c, i) => <path key={i} d={histogramPath(c, max, W, H)} className={`dv-h${i}`} />)}
      </svg>
      <span className={`dv-clip left${clip.shadows ? " on" : ""}`} title="Shadows clipped" />
      <span className={`dv-clip right${clip.highlights ? " on" : ""}`} title="Highlights clipped" />
      <div className="dv-hist-label">{label}</div>
    </div>
  );
}
