import { describe, expect, it } from "vitest";
import type { Person } from "./api";
import { clickSelect, dragFaces, dropAction, gridWindow, namesOf, NO_SELECTION, passStatus, selectedInOrder, splitPeople, suggestKey } from "./model";

const P = (id: number, name: string | null, count: number, suggest: Person["suggest"] = null): Person => ({ id, name, count, cover: id * 10, suggest });

describe("people list", () => {
  const people = [P(1, null, 3), P(2, "bob", 5), P(3, null, 9, { id: 4, name: "Anna", score: 0.7 }), P(4, "Anna", 2), P(5, null, 3)];

  it("puts named people first by name, then groups largest first", () => {
    const { named, unnamed } = splitPeople(people);
    expect(named.map((p) => p.id)).toEqual([4, 2]);
    expect(unnamed.map((p) => p.id)).toEqual([3, 1, 5]);
    expect(namesOf(people)).toEqual(["Anna", "bob"]);
  });

  it("orders numbers in names by value", () => {
    const { named } = splitPeople([P(1, "Person 10", 1), P(2, "person 2", 1), P(3, "Person 1", 1)]);
    expect(named.map((p) => p.name)).toEqual(["Person 1", "person 2", "Person 10"]);
  });

  it("finds people by name and groups by their suggestion", () => {
    const { named, unnamed } = splitPeople(people, " ann");
    expect(named.map((p) => p.id)).toEqual([4]);
    expect(unnamed.map((p) => p.id)).toEqual([3]);
  });

  it("drops a suggestion answered no, for that group and person only", () => {
    const g = people[2];
    expect(suggestKey(g)).toBe("3:4");
    const { unnamed } = splitPeople(people, "", new Set(["3:4"]));
    expect(unnamed.find((p) => p.id === 3)?.suggest).toBeNull();
    expect(splitPeople(people, "", new Set(["3:9"])).unnamed.find((p) => p.id === 3)?.suggest?.name).toBe("Anna");
  });
});

describe("face selection", () => {
  const order = [10, 11, 12, 13, 14];

  it("selects one face on a plain click, toggles with Ctrl, ranges with Shift", () => {
    let s = clickSelect(NO_SELECTION, order, 11, {});
    expect([...s.ids]).toEqual([11]);
    s = clickSelect(s, order, 13, { shift: true });
    expect(selectedInOrder(s, order)).toEqual([11, 12, 13]);
    s = clickSelect(s, order, 12, { toggle: true });
    expect(selectedInOrder(s, order)).toEqual([11, 13]);
    expect(s.anchor).toBe(12);
    s = clickSelect(s, order, 14, { shift: true, toggle: true });
    expect(selectedInOrder(s, order)).toEqual([11, 12, 13, 14]);
    expect([...clickSelect(s, order, 10, {}).ids]).toEqual([10]);
  });

  it("drags the selection when the face is in it, else just that face", () => {
    const s = { ids: new Set([13, 11]), anchor: 11 };
    expect(dragFaces(s, order, 13)).toEqual([11, 13]);
    expect(dragFaces(s, order, 10)).toEqual([10]);
  });
});

describe("drops", () => {
  it("moves faces to another person and merges a person into another", () => {
    expect(dropAction({ faces: [1, 2], from: 5 }, 7)).toEqual({ kind: "move", faces: [1, 2], person: 7 });
    expect(dropAction({ person: 5 }, 7)).toEqual({ kind: "merge", id: 5, into: 7 });
  });

  it("does nothing on its own person or without a drag", () => {
    expect(dropAction({ faces: [1], from: 7 }, 7)).toBeNull();
    expect(dropAction({ faces: [], from: 5 }, 7)).toBeNull();
    expect(dropAction({ person: 7 }, 7)).toBeNull();
    expect(dropAction(null, 7)).toBeNull();
  });
});

describe("face grid window", () => {
  it("renders the rows on screen with overscan", () => {
    expect(gridWindow(0, 300, 100, 4, 50)).toEqual({ first: 0, last: 20, rows: 13 });
    expect(gridWindow(1000, 300, 100, 4, 50)).toEqual({ first: 32, last: 50, rows: 13 });
    expect(gridWindow(0, 300, 100, 4, 0)).toEqual({ first: 0, last: 0, rows: 0 });
  });
});

describe("pass state", () => {
  const base = { models: true, pass: { state: "idle" as const, done: 0, total: 0, error: null }, scanned: 10, faces: 3 };

  it("explains missing models with the fetch script", () => {
    const s = passStatus({ ...base, models: false, fetch: "tools/fetch-models.sh" });
    expect(s?.tone).toBe("warn");
    expect(s?.text).toContain("tools/fetch-models.sh");
  });

  it("shows progress, errors, and nothing when idle", () => {
    expect(passStatus(base)).toBeNull();
    expect(passStatus({ ...base, pass: { state: "running", done: 5, total: 20, error: null } })?.text).toBe("Finding faces: 5 of 20 photos");
    expect(passStatus(base, { done: 7, total: 9 })?.tone).toBe("busy");
    expect(passStatus({ ...base, pass: { state: "error", done: 0, total: 0, error: "bad model" } })).toEqual({ tone: "error", text: "Finding faces stopped: bad model" });
  });
});
