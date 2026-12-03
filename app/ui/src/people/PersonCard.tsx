import { useState } from "react";
import type { Person } from "./api";
import { FACES_MIME, PERSON_MIME } from "./model";
import { FaceImg, facesText, NameField } from "./parts";

export interface DropProps {
  /** A drag of a person or faces began here. */
  onDragPerson: (p: Person) => void;
  /** Something was dropped on `p`; the view knows what is being dragged. */
  onDropOn: (p: Person) => void;
  /** Whether the current drag may land on `p`. */
  canDrop: (p: Person) => boolean;
}

/** Drop-target handlers for a person (card or sidebar row), with a highlight while over it. */
export function useDrop(p: Person, d: DropProps) {
  const [over, setOver] = useState(false);
  const accepts = (e: React.DragEvent) => (e.dataTransfer.types.includes(PERSON_MIME) || e.dataTransfer.types.includes(FACES_MIME)) && d.canDrop(p);
  return {
    over,
    handlers: {
      onDragOver: (e: React.DragEvent) => {
        if (!accepts(e)) return;
        e.preventDefault();
        e.dataTransfer.dropEffect = "move";
        setOver(true);
      },
      onDragLeave: () => setOver(false),
      onDrop: (e: React.DragEvent) => {
        setOver(false);
        if (!accepts(e)) return;
        e.preventDefault();
        d.onDropOn(p);
      },
    },
  };
}

interface Props extends DropProps {
  person: Person;
  names: string[];
  onShow: (p: Person) => void;
  onOpen: (p: Person) => void;
  onName: (p: Person, name: string) => void;
  onAccept: (p: Person) => void;
  onDismiss: (p: Person) => void;
}

/** A person or unnamed group in the overview: the cover face shows their photos, Faces opens
 * the detail; unnamed groups ask "Who is this?". Drag a card onto another to merge. */
export function PersonCard(p: Props) {
  const { person: x } = p;
  const drop = useDrop(x, p);
  const label = x.name ?? "Who is this?";
  return (
    <div
      className={`pp-card${x.name ? "" : " unnamed"}${drop.over ? " drop" : ""}`}
      draggable
      onDragStart={(e) => {
        e.dataTransfer.setData(PERSON_MIME, String(x.id));
        e.dataTransfer.effectAllowed = "move";
        p.onDragPerson(x);
      }}
      {...drop.handlers}
    >
      <button className="pp-cover" title={`Show photos of ${x.name ?? "this group"}`} onClick={() => p.onShow(x)}>
        <FaceImg id={x.cover} />
      </button>
      {x.name ? (
        <div className="pp-name" title={x.name}>
          {x.name}
        </div>
      ) : (
        <NameField names={p.names} placeholder={label} onSubmit={(n) => p.onName(x, n)} />
      )}
      <div className="pp-meta">
        <span>{facesText(x.count)}</span>
        <button className="pp-link" onClick={() => p.onOpen(x)} title="Show every face, to correct or confirm them">
          Faces ›
        </button>
      </div>
      {x.suggest && (
        <div className="pp-suggest">
          <span>
            Is this <b>{x.suggest.name}</b>?
          </span>
          <button className="pp-yes" title={`Yes: add these faces to ${x.suggest.name}`} onClick={() => p.onAccept(x)}>
            ✓
          </button>
          <button className="pp-no" title="No: stop suggesting this" onClick={() => p.onDismiss(x)}>
            ✗
          </button>
        </div>
      )}
    </div>
  );
}
