import { useState } from "react";

const KEY = "nr.people.dismissed";

function load(): Set<string> {
  try {
    return new Set(JSON.parse(localStorage.getItem(KEY) ?? "[]"));
  } catch {
    return new Set();
  }
}

/** Suggestions answered "no" ("group:person" keys), remembered on this machine; the core has no
 * place for them, and a group that changes enough gets a new suggestion anyway. */
export function useDismissed(): [ReadonlySet<string>, (key: string) => void] {
  const [set, setSet] = useState(load);
  const dismiss = (key: string) => {
    const next = new Set(set).add(key);
    setSet(next);
    try {
      localStorage.setItem(KEY, JSON.stringify([...next].slice(-2000)));
    } catch {
      /* private mode: kept for this session only */
    }
  };
  return [set, dismiss];
}
