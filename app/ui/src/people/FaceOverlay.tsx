import { useEffect, useState } from "react";
import { getEdit } from "../develop/api";
import type { Crop } from "../develop/doc";
import { thumbVers } from "../library/useCoreEvents";
import { peopleActions } from "./actions";
import { fetchPhotoFaces, type PhotoFace } from "./api";
import { namesOf } from "./model";
import { NameField } from "./parts";
import { peopleNotice, usePeopleNames, usePeopleTick } from "./store";
import { boxStyle, mapBox } from "./overlay";

const cropOf = (doc: unknown): Crop | null => (doc && typeof doc === "object" && "crop" in doc ? ((doc as { crop: Crop | null }).crop ?? null) : null);

/** Face boxes over the shown photo, labelled with names; click one to name it. Placed inside the
 * photo's box, so it follows fit and zoom. `aspect` is the shown (edited) image's. */
export function FaceOverlay({ id, aspect }: { id: number; aspect: number }) {
  const tick = usePeopleTick();
  const people = usePeopleNames();
  const ver = thumbVers.get(id);
  const [data, setData] = useState<{ id: number; faces: PhotoFace[]; crop: Crop | null } | null>(null);
  const [open, setOpen] = useState<number | null>(null);
  const [msg, setMsg] = useState("");
  useEffect(() => {
    let live = true;
    Promise.all([fetchPhotoFaces(id), getEdit(id).catch(() => null)]).then(
      ([faces, doc]) => live && setData({ id, faces, crop: cropOf(doc) }),
      () => live && setData({ id, faces: [], crop: null }),
    );
    return () => void (live = false);
  }, [id, tick, ver]);
  useEffect(() => (setOpen(null), setMsg("")), [id]);
  useEffect(() => {
    if (!msg) return;
    const t = setTimeout(() => setMsg(""), 4000);
    return () => clearTimeout(t);
  }, [msg]);
  if (data?.id !== id) return null;
  const act = peopleActions(peopleNotice, (e) => setMsg(String((e as Error).message ?? e)));
  const stop = (e: React.SyntheticEvent) => e.stopPropagation();
  const names = namesOf(people);
  return (
    <div className="pp-overlay">
      {data.faces.map((f) => {
        const s = mapBox(f, data.crop, aspect);
        if (!s) return null;
        const label = f.name ?? "Who is this?";
        return (
          <div key={f.id} className={`pp-box${f.name ? " named" : ""}${open === f.id ? " open" : ""}`} style={boxStyle(s)} onMouseDown={stop} onMouseUp={stop}>
            <button className="pp-boxhit" title={f.name ? `${f.name}: click to change` : "Click to name"} onClick={() => setOpen(open === f.id ? null : f.id)} />
            <span className="pp-boxlabel" style={{ transform: s.angle ? `rotate(${-s.angle}deg)` : undefined }}>
              {label}
            </span>
            {open === f.id && (
              <div className={`pp-pop${s.cy > 0.6 ? " up" : ""}`} style={{ transform: s.angle ? `rotate(${-s.angle}deg)` : undefined }} onClick={stop}>
                <NameField
                  names={names}
                  initial={f.name ?? ""}
                  placeholder="Who is this?"
                  autoFocus
                  onSubmit={(n) => act.nameFaces([f.id], n).then((c) => c && setOpen(null))}
                  onCancel={() => setOpen(null)}
                />
                <div className="pp-popacts">
                  {f.name && <button onClick={() => act.reject([f.id], "not_person").then((c) => c && setOpen(null))}>Not {f.name}</button>}
                  <button onClick={() => act.reject([f.id], "not_face").then((c) => c && setOpen(null))}>Not a face</button>
                </div>
              </div>
            )}
          </div>
        );
      })}
      {msg && <div className="pp-overlaymsg">{msg}</div>}
      {!data.faces.length && <div className="pp-overlaymsg">No faces found on this photo</div>}
    </div>
  );
}
