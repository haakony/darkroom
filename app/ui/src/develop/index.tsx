import type { ViewerProps } from "../loupe";

// Stub until the develop implementer replaces it (docs/contracts/m3ui.md).
export function Develop({ view, focus }: ViewerProps) {
  return <div className="empty">Develop (stub) · photo {view.ids[focus]}</div>;
}
