import { useEffect, useState } from "react";

/** A per-viewer preference kept in localStorage; falls back quietly when storage is unavailable. */
export function usePref<T>(key: string, fallback: T): [T, React.Dispatch<React.SetStateAction<T>>] {
  const [v, setV] = useState<T>(() => {
    try {
      const s = localStorage.getItem(`nr.${key}`);
      return s === null ? fallback : (JSON.parse(s) as T);
    } catch {
      return fallback;
    }
  });
  useEffect(() => {
    try {
      localStorage.setItem(`nr.${key}`, JSON.stringify(v));
    } catch {
      /* storage unavailable */
    }
  }, [key, v]);
  return [v, setV];
}
