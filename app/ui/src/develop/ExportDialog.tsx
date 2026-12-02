// Stub until the develop implementer replaces it (docs/contracts/m3ui.md).
export function ExportDialog({ ids, onClose }: { ids: number[]; onClose: () => void }) {
  return (
    <div className="empty" onClick={onClose}>
      Export {ids.length} photos (stub) · click to close
    </div>
  );
}
