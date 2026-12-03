import { useEffect, useMemo, useRef, useState } from "react";
import { usePref } from "../library/prefs";
import type { JobEvent } from "../library/useCoreEvents";
import { peopleActions } from "./actions";
import { fetchPeople, type PeopleList, type Person } from "./api";
import { dropAction, namesOf, passStatus, splitPeople, suggestKey, type Drag } from "./model";
import { facesText } from "./parts";
import { PersonCard } from "./PersonCard";
import { PersonDetail } from "./PersonDetail";
import { setKnownPeople, usePeopleTick } from "./store";
import { useDismissed } from "./useDismissed";
import "./people.css";

interface Props {
  jobs: JobEvent[];
  notice: (s: string) => void;
  onError: (e: unknown) => void;
  /** Filter the library to this person and go back to the grid. */
  onShow: (p: Person) => void;
  /** Show one photo of this person in the loupe. */
  onOpenPhoto: (p: Person, photo: number) => void;
  onExit: () => void;
}

/** Unnamed groups rendered at first and per "Show more"; big catalogs have thousands. */
const PAGE = 120;

/** The People mode: named people, then unnamed groups to name, or one person's faces. */
export function PeopleView(p: Props) {
  const tick = usePeopleTick();
  const [list, setList] = useState<PeopleList | null>(null);
  const [open, setOpen] = useState<number | null>(null);
  const [query, setQuery] = useState("");
  const [singles, setSingles] = usePref("peopleSingles", false);
  const min = singles ? 1 : 2;
  const last = useRef<Person | null>(null);
  const [shown, setShown] = useState(PAGE);
  const [dismissed, dismiss] = useDismissed();
  const drag = useRef<Drag | null>(null);
  const act = useMemo(() => peopleActions(p.notice, p.onError), []);
  const job = p.jobs.find((j) => (j as { kind?: string }).kind === "faces");
  const busy = list?.pass.state === "running" || list?.pass.state === "waiting" || !!job;

  useEffect(() => {
    let live = true;
    fetchPeople(min).then((l) => live && (setList(l), setKnownPeople(l.people)), p.onError);
    return () => void (live = false);
  }, [tick, min]);
  // while the pass runs its counts move; refetch now and then rather than on every event
  const [poll, setPoll] = useState(0);
  useEffect(() => {
    if (!busy) return;
    const t = setTimeout(() => fetchPeople(min).then((l) => (setList(l), setPoll((n) => n + 1)), () => {}), 3000);
    return () => clearTimeout(t);
  }, [busy, poll, tick]);

  useEffect(() => {
    if (open !== null) return;
    const onKey = (e: KeyboardEvent) => e.key === "Escape" && !(e.target instanceof HTMLInputElement) && p.onExit();
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [open]);

  if (!list) return <div className="empty">Loading people…</div>;
  const people = list.people;
  const names = namesOf(people);
  const { named, unnamed } = splitPeople(people, query, dismissed);
  const all = splitPeople(people);
  const ordered = [...all.named, ...all.unnamed];
  const status = passStatus(list, job);
  const byId = (id: number | null | undefined) => people.find((x) => x.id === id);
  const drop = {
    onDragPerson: (x: Person) => (drag.current = { person: x.id }),
    canDrop: (x: Person) => !!dropAction(drag.current, x.id),
    onDropOn: (x: Person) => {
      const a = dropAction(drag.current, x.id);
      drag.current = null;
      if (a?.kind === "move") act.move(a.faces, x);
      else if (a?.kind === "merge") {
        const from = byId(a.id);
        if (from) act.merge(from, x).then((c) => c && open === from.id && setOpen(c.person));
      }
    },
  };
  const card = (x: Person) => (
    <PersonCard
      key={x.id}
      person={x}
      names={names}
      {...drop}
      onShow={p.onShow}
      onOpen={(x) => setOpen(x.id)}
      onName={(x, n) => act.name(x, n)}
      onAccept={(x) => x.suggest && act.merge(x, { ...x, id: x.suggest.id, name: x.suggest.name })}
      onDismiss={(x) => dismiss(suggestKey(x))}
    />
  );

  // a group shrunk below the list's minimum stays open until it is gone
  const current = byId(open) ?? (open !== null && last.current?.id === open ? last.current : undefined);
  last.current = current ?? null;
  const banner = status && <div className={`pp-pass ${status.tone}`}>{status.text}</div>;
  if (current)
    return (
      <div className="pp-view">
        {banner}
        <PersonDetail
          person={current}
          people={ordered}
          names={names}
          act={act}
          {...drop}
          onDragFaces={(faces, from) => (drag.current = { faces, from })}
          onBack={() => setOpen(null)}
          onShow={p.onShow}
          onOpenPhoto={p.onOpenPhoto}
          onGo={setOpen}
        />
      </div>
    );

  const total = named.length + unnamed.length;
  return (
    <div className="pp-view">
      <div className="pp-top">
        <span className="pp-title">People</span>
        <span className="dim">
          {named.length.toLocaleString("en")} named · {unnamed.length.toLocaleString("en")} to name · {facesText(list.faces)} in {list.scanned.toLocaleString("en")} photos
        </span>
        <span className="spacer" />
        <label className="dim" title="Also list groups of a single face">
          <input type="checkbox" checked={singles} onChange={(e) => setSingles(e.target.checked)} /> Single faces
        </label>
        <input className="pp-search" value={query} placeholder="Find a person" onChange={(e) => setQuery(e.target.value)} onKeyDown={(e) => e.key === "Escape" && setQuery("")} />
      </div>
      {banner}
      <div className="pp-scroll">
        {named.length > 0 && (
          <section>
            <div className="pp-sec">Named</div>
            <div className="pp-cards">{named.map(card)}</div>
          </section>
        )}
        {unnamed.length > 0 && (
          <section>
            <div className="pp-sec">
              Who is this? <span className="dim">Name a group, or drag it onto a person to merge them.</span>
            </div>
            <div className="pp-cards">{unnamed.slice(0, shown).map(card)}</div>
            {unnamed.length > shown && (
              <button className="pp-more" onClick={() => setShown((n) => n + PAGE)}>
                Show more ({(unnamed.length - shown).toLocaleString("en")} left)
              </button>
            )}
          </section>
        )}
        {!total && <div className="empty">{query ? `Nobody called “${query}”.` : list.models ? "No faces found yet." : "No faces: face recognition is not set up."}</div>}
      </div>
    </div>
  );
}
