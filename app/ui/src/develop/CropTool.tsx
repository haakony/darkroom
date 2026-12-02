import { ASPECTS, aspectRatio, FULL, MAX_ANGLE, setAngle, setAspect, type AspectKey } from "./crop";
import type { Crop } from "./doc";
import { Slider } from "./Slider";

export interface CropState {
  value: Crop;
  /** The crop before the current straighten, so turning back gives the crop back. */
  base: Crop;
  aspect: AspectKey;
  ratio: number | null;
}

export function openCrop(crop: Crop | null, a: number): CropState {
  const value = crop ?? FULL;
  return { value, base: value, aspect: crop ? "free" : "original", ratio: crop ? null : a };
}

/** The doc's crop after Done: none when the whole upright frame is kept. */
export function cropResult(c: Crop): Crop | null {
  const full = Math.abs(c.x) < 1e-4 && Math.abs(c.y) < 1e-4 && Math.abs(c.w - 1) < 1e-4 && Math.abs(c.h - 1) < 1e-4;
  return full && Math.abs(c.angle) < 0.01 ? null : c;
}

interface Props {
  state: CropState;
  aspect: number;
  onState(s: CropState): void;
  onDone(): void;
  onCancel(): void;
}

/** Crop and straighten drawer: aspect presets, flip, angle, reset, cancel (Esc) and done (Enter). */
export function CropTool({ state, aspect: a, onState, onDone, onCancel }: Props) {
  const pick = (key: AspectKey) => {
    const ratio = aspectRatio(key, a, state.value);
    const value = setAspect(state.value, ratio, a);
    onState({ value, base: value, aspect: key, ratio });
  };
  const flip = () => {
    if (state.ratio === null) return;
    const ratio = 1 / state.ratio;
    // start again from the whole frame so the swapped shape has room
    const value = setAspect({ ...FULL, angle: state.value.angle }, ratio, a);
    onState({ ...state, value, base: value, ratio });
  };
  return (
    <div className="dv-croptool">
      <div className="dv-group">Aspect</div>
      <div className="dv-chips">
        {ASPECTS.map((x) => (
          <button key={x.key} className={state.aspect === x.key ? "on" : ""} onClick={() => pick(x.key)}>
            {x.label}
          </button>
        ))}
        <button title="Swap portrait and landscape" disabled={state.ratio === null || state.ratio === 1} onClick={flip}>
          ⟲
        </button>
      </div>
      <Slider
        label="Angle"
        value={state.value.angle}
        min={-MAX_ANGLE}
        max={MAX_ANGLE}
        step={0.1}
        digits={1}
        onValue={(v) => onState({ ...state, value: setAngle(state.base, v, a) })}
        onReset={() => onState({ ...state, value: setAngle(state.base, 0, a) })}
      />
      <div className="dv-row dv-end">
        <button onClick={() => onState({ value: FULL, base: FULL, aspect: "original", ratio: a })}>Reset</button>
        <span className="dv-spacer" />
        <button onClick={onCancel}>Cancel</button>
        <button className="primary" onClick={onDone}>
          Done
        </button>
      </div>
      <div className="dv-dim">Drag the corners or edges; drag inside to move. Enter applies, Esc cancels.</div>
    </div>
  );
}
