import type { Crop } from "../develop/doc";

/** A face box in 0..1 of the shown image: centre, size and its turn in degrees (clockwise). */
export interface ShownBox {
  cx: number;
  cy: number;
  w: number;
  h: number;
  angle: number;
}

/** Maps a box in 0..1 of the unedited upright photo onto the image the loupe shows, which is the
 * edit's crop turned by its angle (nr-image geom.rs). `shown` is that image's width / height. */
export function mapBox(b: { x: number; y: number; w: number; h: number }, crop: Crop | null | undefined, shown: number): ShownBox | null {
  const c = crop ?? { x: 0, y: 0, w: 1, h: 1, angle: 0 };
  if (c.w <= 0 || c.h <= 0) return null;
  // the upright photo's aspect: the shown image is c.w * a wide for c.h high
  const a = shown > 0 ? (shown * c.h) / c.w : 1;
  const r = (c.angle * Math.PI) / 180;
  const [sin, cos] = [Math.sin(r), Math.cos(r)];
  const dx = (b.x + b.w / 2 - (c.x + c.w / 2)) * a;
  const dy = b.y + b.h / 2 - (c.y + c.h / 2);
  const du = cos * dx - sin * dy;
  const dv = sin * dx + cos * dy;
  const out = { cx: du / (c.w * a) + 0.5, cy: dv / c.h + 0.5, w: b.w / c.w, h: b.h / c.h, angle: c.angle };
  const inside = out.cx >= 0 && out.cx <= 1 && out.cy >= 0 && out.cy <= 1;
  return inside ? out : null;
}

/** CSS placement inside the shown image's box. */
export const boxStyle = (s: ShownBox): React.CSSProperties => ({
  left: `${(s.cx - s.w / 2) * 100}%`,
  top: `${(s.cy - s.h / 2) * 100}%`,
  width: `${s.w * 100}%`,
  height: `${s.h * 100}%`,
  transform: s.angle ? `rotate(${s.angle}deg)` : undefined,
});
