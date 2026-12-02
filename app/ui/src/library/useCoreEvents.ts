import { useCallback, useEffect, useRef, useState } from "react";
import { connectEvents, type CoreEvent } from "../api/client";

export type JobEvent = Extract<CoreEvent, { type: "job" }>;

const FLUSH_MS = 250;
const REFETCH_MS = 1000;

/** Core events, batched so a busy indexer re-renders the app at most four times a second. */
export function useCoreEvents(onPhotos: () => void, onXmp?: (failed: number, reason: string) => void) {
  const [jobs, setJobs] = useState<JobEvent[]>([]);
  const [tick, setTick] = useState(0);
  const vers = useRef(new Map<number, number>());
  const cb = useRef(onPhotos);
  cb.current = onPhotos;
  const xmpCb = useRef(onXmp);
  xmpCb.current = onXmp;

  useEffect(() => {
    const pending = new Map<number, JobEvent>();
    let flushTimer = 0;
    let photosTimer = 0;
    let thumbs = false;
    const flush = () => {
      flushTimer = 0;
      if (thumbs) setTick((t) => t + 1);
      thumbs = false;
      if (!pending.size) return;
      const batch = [...pending.values()];
      pending.clear();
      setJobs((old) => {
        const byRoot = new Map(old.map((j) => [j.root, j]));
        for (const j of batch) {
          if (j.phase === "done") byRoot.delete(j.root);
          else byRoot.set(j.root, j);
        }
        return [...byRoot.values()];
      });
    };
    const later = () => (flushTimer ||= window.setTimeout(flush, FLUSH_MS));
    const stop = connectEvents((e) => {
      if (e.type === "thumb") {
        vers.current.set(e.id, e.ver);
        thumbs = true;
        later();
      } else if (e.type === "job") {
        pending.set(e.root, e);
        later();
      } else if (e.type === "xmp") {
        xmpCb.current?.(e.failed, e.reason);
      } else if (e.type === "photos") {
        photosTimer ||= window.setTimeout(() => {
          photosTimer = 0;
          cb.current();
        }, REFETCH_MS);
      }
    });
    return () => {
      stop();
      clearTimeout(flushTimer);
      clearTimeout(photosTimer);
    };
  }, []);

  const thumbVer = useCallback((id: number) => vers.current.get(id), [tick]);
  return { jobs, thumbVer };
}

const PHASES = { scan: "scanning", metadata: "reading metadata", thumbs: "making thumbnails", done: "done" };

export function jobText(j: JobEvent, rootName: string): string {
  const n = j.total ? `${j.done.toLocaleString()} / ${j.total.toLocaleString()}` : j.done.toLocaleString();
  return `Indexing ${rootName}: ${PHASES[j.phase]} ${n}`;
}
