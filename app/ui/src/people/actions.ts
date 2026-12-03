import { mergePerson, moveFaces, nameFaces, rejectFaces, renamePerson, type PeopleChanged, type Person, type RejectReason } from "./api";
import { personLabel } from "./model";
import { peopleChanged } from "./store";
import { facesText } from "./parts";

const q = (p: Pick<Person, "name"> | undefined) => (p?.name ? `“${p.name}”` : "the unnamed group");

/** People requests that announce themselves and tell every open view to refetch. Each resolves
 * to what changed, or null after reporting the error. */
export function peopleActions(notice: (s: string) => void, error: (e: unknown) => void) {
  const run = (req: Promise<PeopleChanged>, msg: string) =>
    req.then(
      (c) => (peopleChanged(), notice(`${msg} · Ctrl+Z undoes`), c),
      (e) => (error(e), null),
    );
  return {
    /** Names a group or renames a person (a name in use merges into that person). */
    name: (p: Person, name: string) => run(renamePerson(p.id, name), p.name ? `Renamed ${q(p)} to “${name}”` : `Named ${facesText(p.count)} “${name}”`),
    merge: (from: Person, into: Person) => run(mergePerson(from.id, into.id), `Merged ${q(from)} into ${q(into)}`),
    move: (faces: number[], to: Pick<Person, "id" | "name">) => run(moveFaces(faces, to.id), `Moved ${facesText(faces.length)} to ${q(to)}`),
    confirm: (faces: number[], p: Person) => run(moveFaces(faces, p.id), `Confirmed ${facesText(faces.length)} as ${personLabel(p)}`),
    /** Faces to the person called `name`, made when there is none. */
    nameFaces: (faces: number[], name: string) => run(nameFaces(name, faces), `${facesText(faces.length)} now “${name}”`),
    reject: (faces: number[], reason: RejectReason, from?: Person) =>
      run(rejectFaces(faces, reason), reason === "not_face" ? `Hid ${facesText(faces.length)}: not a face` : `Took ${facesText(faces.length)} out of ${q(from)}`),
  };
}

export type PeopleActions = ReturnType<typeof peopleActions>;
