import { useEffect, useSyncExternalStore } from "react";
import { fetchPeople, type Person } from "./api";

/** Shared people state outside React: a tick bumped on every people change (events, undo, the
 * user's own edits), the loupe's face overlay switch, the last known names and a notice. */
const state = { tick: 0, overlay: false, people: [] as Person[], notice: { text: "", n: 0 } };
const subs = new Set<() => void>();
const emit = () => subs.forEach((f) => f());
const subscribe = (f: () => void) => (subs.add(f), () => void subs.delete(f));

export const peopleChanged = () => ((state.tick += 1), emit());
export const toggleOverlay = () => ((state.overlay = !state.overlay), emit());
/** A notice for the status bar from places without one (the loupe overlay). */
export const peopleNotice = (text: string) => ((state.notice = { text, n: state.notice.n + 1 }), emit());
export const setKnownPeople = (people: Person[]) => ((state.people = people), emit());

export const usePeopleTick = () => useSyncExternalStore(subscribe, () => state.tick);
export const useOverlay = () => useSyncExternalStore(subscribe, () => state.overlay);
export const useKnownPeople = () => useSyncExternalStore(subscribe, () => state.people);
export const usePeopleNotice = () => useSyncExternalStore(subscribe, () => state.notice);

let loading = -1;
/** Named people (the People view also stores the groups it lists), refetched after each change. */
export function usePeopleNames(): Person[] {
  const tick = usePeopleTick();
  const people = useKnownPeople();
  useEffect(() => {
    if (loading === tick) return;
    loading = tick;
    fetchPeople(1_000_000).then(
      (l) => setKnownPeople(l.people),
      () => {},
    );
  }, [tick]);
  return people;
}
