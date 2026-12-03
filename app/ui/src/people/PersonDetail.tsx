import { useEffect, useMemo, useState } from "react";
import type { PeopleActions } from "./actions";
import { CoreError, fetchPersonFaces, type Face, type Person } from "./api";
import { FaceGrid } from "./FaceGrid";
import { clickSelect, dragFaces, NO_SELECTION, personLabel, selectedInOrder, type Selection } from "./model";
import { FaceImg, facesText, NameField } from "./parts";
import { useDrop, type DropProps } from "./PersonCard";
import { usePeopleTick } from "./store";

interface Props extends DropProps {
  person: Person;
  people: Person[];
  names: string[];
  act: PeopleActions;
  onBack: () => void;
  onShow: (p: Person) => void;
  onOpenPhoto: (p: Person, photo: number) => void;
  /** Faces dragged from here: the view remembers them for the drop. */
  onDragFaces: (faces: number[], from: number) => void;
  /** Go to another person (after a merge or a rename into an existing name). */
  onGo: (id: number | null) => void;
}

/** One person or group: every face, multi-select to move, confirm or take out; rename; merge. */
export function PersonDetail(p: Props) {
  const { person, act } = p;
  const tick = usePeopleTick();
  const [faces, setFaces] = useState<Face[] | null>(null);
  const [sel, setSel] = useState<Selection>(NO_SELECTION);
  const [err, setErr] = useState("");
  useEffect(() => {
    // a person merged away or undone out of existence: back to the overview
    fetchPersonFaces(person.id).then(setFaces, (e) => (e instanceof CoreError && e.status === 404 ? p.onGo(null) : setErr(String(e.message ?? e))));
  }, [person.id, tick]);
  useEffect(() => setSel(NO_SELECTION), [person.id]);
  const order = useMemo(() => faces?.map((f) => f.id) ?? [], [faces]);
  const chosen = selectedInOrder(sel, order);
  const autoChosen = faces?.filter((f) => sel.ids.has(f.id) && f.state === "auto").map((f) => f.id) ?? [];
  const others = p.people.filter((x) => x.id !== person.id);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const t = e.target;
      if (t instanceof HTMLInputElement || t instanceof HTMLSelectElement || t instanceof HTMLTextAreaElement) return;
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "a") return e.preventDefault(), setSel({ ids: new Set(order), anchor: order[0] ?? null });
      if (e.key !== "Escape") return;
      if (sel.ids.size) setSel(NO_SELECTION);
      else p.onBack();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  });

  const done = (c: unknown) => c && setSel(NO_SELECTION);
  const merge = (into: number) => {
    const target = others.find((x) => x.id === into);
    if (target) act.merge(person, target).then((c) => c && p.onGo(c.person));
  };
  const rename = (name: string) => act.name(person, name).then((c) => c && c.person !== person.id && p.onGo(c.person));
  const label = personLabel(person);

  return (
    <div className="pp-detail">
      <div className="pp-head">
        <button className="pp-back" onClick={p.onBack} title="Back to everyone (Esc)">
          ‹ People
        </button>
        <div className="pp-headface">
          <FaceImg id={person.cover} size={96} />
        </div>
        <NameField key={person.id} names={p.names} initial={person.name ?? ""} placeholder="Who is this?" onSubmit={rename} />
        <span className="dim">{facesText(faces?.length ?? person.count)}</span>
        <button onClick={() => p.onShow(person)}>Show photos</button>
        <span className="spacer" />
        <select value="" onChange={(e) => e.target.value && merge(Number(e.target.value))} title="Move every face of this person into another and remove this one">
          <option value="">Merge into…</option>
          {others.map((x) => (
            <option key={x.id} value={x.id}>
              {x.name ?? `Unnamed group (${facesText(x.count)})`}
            </option>
          ))}
        </select>
      </div>
      <div className={`pp-selbar${chosen.length ? "" : " idle"}`}>
        {chosen.length ? (
          <>
            <b>{chosen.length.toLocaleString("en")} selected</b>
            <NameField key={`${person.id}:${tick}`} names={p.names} placeholder="Move to person…" submit="Move" onSubmit={(n) => act.nameFaces(chosen, n).then(done)} />
            {person.name && autoChosen.length > 0 && <button onClick={() => act.confirm(autoChosen, person).then(done)}>Confirm as {person.name}</button>}
            <button onClick={() => act.reject(chosen, "not_person", person).then(done)} title="These are faces, but of someone else: they go back to grouping">
              {person.name ? `Not ${person.name}` : "Not this person"}
            </button>
            <button onClick={() => act.reject(chosen, "not_face").then(done)} title="Not a face at all: hidden for good">
              Not a face
            </button>
            <button className="pp-link" onClick={() => setSel(NO_SELECTION)}>
              Clear
            </button>
          </>
        ) : (
          <span className="dim">
            Click faces to select them (Shift for a range, Ctrl to add), then move them or drag them onto a person. Faces marked ? were grouped automatically.
          </span>
        )}
      </div>
      {err && <div className="err pad">{err}</div>}
      <div className="pp-body">
        {!faces ? (
          <div className="empty">Loading faces…</div>
        ) : !faces.length ? (
          <div className="empty">No faces left in {label}.</div>
        ) : (
          <FaceGrid
            faces={faces}
            selected={sel.ids}
            onClick={(f, e) => setSel((s) => clickSelect(s, order, f.id, { shift: e.shiftKey, toggle: e.ctrlKey || e.metaKey }))}
            onDragStart={(f) => {
              const ids = dragFaces(sel, order, f.id);
              p.onDragFaces(ids, person.id);
              return ids;
            }}
            onOpen={(f) => p.onOpenPhoto(person, f.photo)}
          />
        )}
        <aside className="pp-targets">
          <div className="panel-title">Drag faces onto</div>
          {others.map((x) => (
            <Target key={x.id} person={x} drop={p} />
          ))}
        </aside>
      </div>
    </div>
  );
}

function Target({ person, drop }: { person: Person; drop: DropProps }) {
  const d = useDrop(person, drop);
  return (
    <div className={`pp-target${d.over ? " drop" : ""}`} {...d.handlers}>
      <FaceImg id={person.cover} size={64} />
      <span className="tree-name">{personLabel(person)}</span>
      <span className="tree-count">{person.count.toLocaleString("en")}</span>
    </div>
  );
}
