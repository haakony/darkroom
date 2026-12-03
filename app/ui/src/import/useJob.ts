import { useEffect, useRef, useState } from "react";
import { connectEvents, fetchImport, type ImportEvent, type ImportJob } from "../api/client";

const POLL_MS = 700;

/** Runs one import job to its end: job events for progress, polling as the fallback. */
export function useJob(job: number | null, onEnd: (j: ImportJob) => void) {
  const [state, setState] = useState<ImportJob | null>(null);
  const end = useRef(onEnd);
  end.current = onEnd;
  useEffect(() => {
    if (job === null) return setState(null);
    let live = true;
    let timer = 0;
    const poll = () =>
      fetchImport(job).then(
        (j) => {
          if (!live) return;
          setState(j);
          if (j.state === "running") timer = window.setTimeout(poll, POLL_MS);
          else ((live = false), end.current(j));
        },
        () => live && (timer = window.setTimeout(poll, POLL_MS * 2)),
      );
    const stop = connectEvents((e) => {
      const ev = e as unknown as ImportEvent;
      if (!live || ev.type !== "job" || ev.kind !== "import" || ev.job !== job) return;
      setState((s) => s && { ...s, phase: ev.phase, done: ev.done, total: ev.total });
      if (ev.state !== "running") (clearTimeout(timer), poll());
    });
    poll();
    return () => {
      live = false;
      clearTimeout(timer);
      stop();
    };
  }, [job]);
  return state;
}
