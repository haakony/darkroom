import { json } from "../api/client";

/** An unnamed group's closest named person (`GET /api/people`). */
export interface Suggestion {
  id: number;
  name: string;
  score: number;
}

/** A named person or an unnamed group of faces. */
export interface Person {
  id: number;
  name: string | null;
  count: number;
  cover: number | null;
  suggest: Suggestion | null;
}

export type PassName = "off" | "idle" | "running" | "waiting" | "error";

export interface PassState {
  state: PassName;
  done: number;
  total: number;
  error: string | null;
}

export interface PeopleList {
  /** False when the face models are not installed; `fetch` then names the script. */
  models: boolean;
  fetch?: string;
  pass: PassState;
  /** Photos the pass has looked at, and faces found on them. */
  scanned: number;
  faces: number;
  people: Person[];
}

export type FaceState = "auto" | "confirmed" | "rejected";

/** A face box in 0..1 of the unedited, upright photo. */
export interface Face {
  id: number;
  photo: number;
  x: number;
  y: number;
  w: number;
  h: number;
  score: number;
  person: number | null;
  state: FaceState;
}

/** A face on a photo with its person's name, when named. */
export interface PhotoFace extends Face {
  name: string | null;
}

/** What a people change touched (`{person, people, photos}`). */
export interface PeopleChanged {
  person: number | null;
  people: number[];
  photos: number[];
}

export type RejectReason = "not_face" | "not_person";

/** An error with the core's plain message, which is meant to be shown. */
export class CoreError extends Error {
  constructor(
    message: string,
    readonly status: number,
  ) {
    super(message);
  }
}

async function call<T>(url: string, init?: RequestInit): Promise<T> {
  const r = await fetch(url, init);
  if (!r.ok) throw new CoreError((await r.text()) || `${r.status}`, r.status);
  return r.json();
}

const send = (method: string, body: unknown): RequestInit => ({ ...json(body), method });

/** Named people, then unnamed groups of at least `min` faces. */
export const fetchPeople = (min = 2) => call<PeopleList>(`/api/people?min=${min}`);
export const fetchPersonFaces = (id: number) => call<Face[]>(`/api/people/${id}/faces`);
export const fetchPhotoFaces = (photo: number) => call<PhotoFace[]>(`/api/photos/${photo}/faces`);

/** Gives faces to the person called `name`, made when there is none. */
export const nameFaces = (name: string, faces: number[]) => call<PeopleChanged>("/api/people", json({ name, faces }));
/** Names a group or renames a person; a name in use merges into that person. */
export const renamePerson = (id: number, name: string) => call<PeopleChanged>(`/api/people/${id}`, send("PATCH", { name }));
export const mergePerson = (id: number, into: number) => call<PeopleChanged>(`/api/people/${id}/merge`, json({ into }));
export const moveFaces = (faces: number[], person: number) => call<PeopleChanged>("/api/faces/move", json({ faces, person }));
export const rejectFaces = (faces: number[], reason: RejectReason) => call<PeopleChanged>("/api/faces/reject", json({ faces, reason }));

export const cropUrl = (face: number, size = 160) => `/api/faces/${face}/crop?size=${size}`;
