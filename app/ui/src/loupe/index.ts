import type { MarkChange, ViewData } from "../api/client";
import { Placeholder } from "./Placeholder";

/** The contract between App (library) and the viewers; see docs/contracts/m1.md. */
export interface ViewerProps {
  view: ViewData;
  version: number;
  focus: number;
  selection: Set<number>;
  onFocus(index: number): void;
  onSelection(next: Set<number>): void;
  onMark(indices: number[], change: MarkChange): void;
  onExit(): void;
}

// Stubs until the loupe implementer replaces them.
export const Loupe = (p: ViewerProps) => Placeholder({ name: "Loupe", ...p });
export const Compare = (p: ViewerProps) => Placeholder({ name: "Compare", ...p });
export const Survey = (p: ViewerProps) => Placeholder({ name: "Survey", ...p });
export const Cull = (p: ViewerProps) => Placeholder({ name: "Cull", ...p });
