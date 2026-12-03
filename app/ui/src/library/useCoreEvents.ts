import { useCallback, useEffect, useRef, useState } from "react";
import { connectEvents, type CoreEvent } from "../api/client";
import { peopleChanged } from "../people/store";

export type JobEvent = Extract<CoreEvent, { type: "job" }>;

const FLUSH_MS = 250;
const REFETCH_MS = 1000;

/** Core events, batched so a busy indexer re-renders the app at most four times a second; people
 * events bump the shared people tick (people/store). */
export function useCoreEvents(onPhotos: () => void, onXmp?: (failed: number, reason: string) => void) {
  const [jobs, setJobs] = useState<JobEvent[]>([]);
  const [tick, setTick] = useState(0);
  const vers = useRef(new Map<number, number>());
  const cb = useRef(onPhotos);
  cb.current = onPhotos;
  const xmpCb = useRef(onXmp);
  xmpCb.current = onXmp;

  useEffect(() => {
    const pending = new Map<string, JobEvent>();
    let flushTimer = 0;
    let photosTimer = 0;
    let peopleTimer = 0;
    let thumbs = false;
    const flush = () => {
      flushTimer = 0;
      if (thumbs) setTick((t) => t + 1);
      thumbs = false;
      if (!pending.size) return;
      const batch = [...pending.values()];
      pending.clear();
      setJobs((old) => {
        const byRoot = new Map(old.map((j) => [jobKey(j), j]));
        for (const j of batch) {
          if (jobDone(j)) byRoot.delete(jobKey(j));
          else byRoot.set(jobKey(j), j);
        }
        return [...byRoot.values()];
      });
    };
    const later = () => (flushTimer ||= window.setTimeout(flush, FLUSH_MS));
    const stop = connectEvents((e) => {
      if (e.type === "thumb") {
        vers.current.set(e.id, e.ver);
        thumbVers.set(e.id, e.ver);
        thumbs = true;
        later();
      } else if (e.type === "job") {
        pending.set(jobKey(e), e);
        later();
      } else if (e.type === "xmp") {
        xmpCb.current?.(e.failed, e.reason);
      } else if (e.type === "people") {
        peopleTimer ||= window.setTimeout(() => {
          peopleTimer = 0;
          peopleChanged();
        }, REFETCH_MS);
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
      clearTimeout(peopleTimer);
    };
  }, []);

  const thumbVer = useCallback((id: number) => vers.current.get(id), [tick]);
  return { jobs, thumbVer };
}

/** Latest thumbnail version per photo seen this session; viewers add it as `?v=`. */
export const thumbVers = new Map<number, number>();

const PHASES = { scan: "scanning", metadata: "reading metadata", thumbs: "making thumbnails", done: "done" };

type AnyJob = JobEvent & { kind?: string; job?: number; state?: string };

/** Indexer jobs are keyed by root; apply, import and faces jobs carry a `kind` and a job id. */
export const jobKey = (j: JobEvent) => ((j as AnyJob).kind ? `${(j as AnyJob).kind}:${(j as AnyJob).job ?? ""}` : `root:${j.root}`);

const jobDone = (j: JobEvent) => {
  const a = j as AnyJob;
  return a.phase === "done" || a.state === "done" || a.state === "failed" || (!!a.kind && !!a.total && a.done >= a.total);
};

const KINDS: Record<string, string> = { apply: "Applying settings", import: "Importing Lightroom catalog", faces: "Finding faces" };

export function jobText(j: JobEvent, rootName: string): string {
  const n = j.total ? `${j.done.toLocaleString()} / ${j.total.toLocaleString()}` : j.done.toLocaleString();
  const kind = (j as AnyJob).kind;
  if (kind) return `${KINDS[kind] ?? kind}${kind === "import" && j.phase ? ` (${j.phase})` : ""}: ${n}`;
  return `Indexing ${rootName}: ${PHASES[j.phase]} ${n}`;
}
