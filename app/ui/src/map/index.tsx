import type { ViewerProps } from "../loupe";

// Stub until the map implementer replaces it (docs/contracts/m3ui.md).
export function MapView({ view }: ViewerProps) {
  return <div className="empty">Map (stub) · {view.count} photos in view</div>;
}
