import type { ViewerProps } from "./index";

export function Placeholder({ name, view, focus, onExit }: ViewerProps & { name: string }) {
  return (
    <div className="empty" onDoubleClick={onExit}>
      {name} view (stub) · photo {view.ids[focus]} · double-click to go back
    </div>
  );
}
