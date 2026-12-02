import { useMemo, useRef, useState } from "react";
import type { AnyLayout } from "./geometry";

interface Props {
  layout: AnyLayout;
  offset: number;
  height: number;
  onScrub: (offset: number) => void;
}

/** Scroll track with year (or group) marks; dragging jumps anywhere in the library. */
export function Scrubber({ layout, offset, height, onScrub }: Props) {
  const track = useRef<HTMLDivElement>(null);
  const [drag, setDrag] = useState<number | null>(null);
  const range = Math.max(1, layout.total - height);
  const thumbH = Math.max(28, (height / Math.max(layout.total, 1)) * height);
  const thumbY = (offset / range) * (height - thumbH);

  const marks = useMemo(() => {
    const out: { y: number; text: string }[] = [];
    let last = "";
    layout.sections.forEach((s, i) => {
      const key = /^\d{4}-/.test(s.label) ? s.label.slice(0, 4) : s.label;
      if (!key || key === last) return;
      last = key;
      const y = (layout.tops[i] / Math.max(layout.total, 1)) * height;
      if (!out.length || y - out[out.length - 1].y > 16) out.push({ y, text: key });
    });
    return out;
  }, [layout, height]);

  const labelAt = (y: number) => {
    const target = (y / height) * layout.total;
    let s = 0;
    while (s + 1 < layout.tops.length && layout.tops[s + 1] <= target) s++;
    return layout.sections[s]?.label ?? "";
  };

  const fromPointer = (e: React.PointerEvent) => {
    const r = track.current!.getBoundingClientRect();
    const y = Math.min(height, Math.max(0, e.clientY - r.top));
    setDrag(y);
    onScrub((y / height) * layout.total - height / 2);
  };

  if (layout.total <= height) return <div className="scrubber" />;
  return (
    <div
      className={`scrubber${drag !== null ? " active" : ""}`}
      ref={track}
      onPointerDown={(e) => {
        e.currentTarget.setPointerCapture(e.pointerId);
        fromPointer(e);
      }}
      onPointerMove={(e) => drag !== null && fromPointer(e)}
      onPointerUp={() => setDrag(null)}
    >
      {marks.map((m) => (
        <div key={m.text + m.y} className="scrub-mark" style={{ top: m.y }}>
          {m.text}
        </div>
      ))}
      <div className="scrub-thumb" style={{ top: thumbY, height: thumbH }} />
      {drag !== null && (
        <div className="scrub-bubble" style={{ top: drag }}>
          {labelAt(drag)}
        </div>
      )}
    </div>
  );
}
