import { useEffect, useRef } from "react";
import type { Mode } from "../App";
import { indexOfId } from "../library/lookup";
import type { Library } from "../useLibrary";
import type { Person } from "./api";
import { personLabel } from "./model";
import { peopleChanged, usePeopleNames, usePeopleNotice, usePeopleTick } from "./store";

/** The library side of people: the person filter and its chip name, opening a person's photo in
 * the loupe, and refreshing the info panel and a person-filtered view after people changes. */
export function usePeopleApp(lib: Library, setMode: (m: Mode) => void, notice: (s: string) => void) {
  const people = usePeopleNames();
  const tick = usePeopleTick();
  const person = lib.spec.filter.person;
  const pending = useRef<number | null>(null);
  const said = usePeopleNotice();
  useEffect(() => void (said.text && notice(said.text)), [said]);

  useEffect(() => {
    if (!tick) return;
    lib.refreshInfo();
    if (person !== undefined) lib.reload();
  }, [tick]);

  // after "show this face's photo": focus it once the person's view has landed
  useEffect(() => {
    const id = pending.current;
    if (id === null || !lib.view || lib.spec.filter.person === undefined) return;
    const i = indexOfId(lib.view, id);
    pending.current = null;
    // a photo folded inside a stack is not in the view: the grid shows the person instead
    if (i >= 0) lib.setFocus(i);
    setMode(i >= 0 ? "loupe" : "grid");
  }, [lib.view]);

  const filterTo = (id: number | undefined) => lib.setSpec((s) => ({ ...s, filter: { ...s.filter, person: id } }));
  return {
    /** Named people, for the left panel's count. */
    named: people.filter((p) => p.name !== null).length,
    open: () => setMode("people"),
    /** Library filtered to one person, back in the grid. */
    show: (p: Pick<Person, "id">) => (filterTo(p.id), setMode("grid")),
    clear: () => filterTo(undefined),
    openPhoto: (p: Pick<Person, "id">, photo: number) => ((pending.current = photo), filterTo(p.id)),
    /** The filter chip's name, when filtering by a person. */
    chip: person === undefined ? undefined : personLabel(people.find((p) => p.id === person)),
    history: (which: "undo" | "redo") => (peopleChanged(), notice(`${which === "undo" ? "Undid" : "Redid"} people change`)),
  };
}
