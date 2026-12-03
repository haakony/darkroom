import { useId, useState } from "react";
import { cropUrl } from "./api";

/** A name with completions from the names in use; Enter or ✓ submits, Escape cancels. */
export function NameField(p: {
  names: string[];
  initial?: string;
  placeholder?: string;
  autoFocus?: boolean;
  /** Text on the submit button; a ✓ when absent. */
  submit?: string;
  onSubmit: (name: string) => unknown;
  onCancel?: () => void;
}) {
  const list = useId();
  const [v, setV] = useState(p.initial ?? "");
  const name = v.trim();
  const go = () => name && name !== (p.initial ?? "") && p.onSubmit(name);
  return (
    <form
      className="pp-namefield"
      onSubmit={(e) => (e.preventDefault(), go())}
      onMouseDown={(e) => e.stopPropagation()}
      onClick={(e) => e.stopPropagation()}
    >
      <input
        value={v}
        list={list}
        placeholder={p.placeholder ?? "Name"}
        autoFocus={p.autoFocus}
        spellCheck={false}
        onChange={(e) => setV(e.target.value)}
        onKeyDown={(e) => {
          e.stopPropagation();
          if (e.key === "Escape") (setV(p.initial ?? ""), p.onCancel?.(), e.currentTarget.blur());
        }}
      />
      <datalist id={list}>
        {p.names.map((n) => (
          <option key={n} value={n} />
        ))}
      </datalist>
      <button type="submit" disabled={!name || name === (p.initial ?? "")} title="Save the name">
        {p.submit ?? "✓"}
      </button>
    </form>
  );
}

/** A face crop; synthetic or unreadable photos have none, so a silhouette stands in. */
export function FaceImg({ id, size = 160 }: { id: number | null; size?: number }) {
  const [failed, setFailed] = useState<number | null>(null);
  if (id === null || failed === id) return <div className="pp-noface" aria-label="No crop" />;
  return <img className="pp-crop" src={cropUrl(id, size)} alt="" draggable={false} loading="lazy" onError={() => setFailed(id)} />;
}

export const facesText = (n: number) => `${n.toLocaleString("en")} face${n === 1 ? "" : "s"}`;
