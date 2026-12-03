import { lazy, Suspense } from "react";
import type { ViewerProps } from "../loupe";

// MapLibre is about 1 MB, so the map loads the first time the view opens.
const Lazy = lazy(() => import("./MapView"));

export function MapView(p: ViewerProps) {
  return (
    <Suspense fallback={<div className="empty">Loading map…</div>}>
      <Lazy {...p} />
    </Suspense>
  );
}
