import type { MarkChange, ViewData } from "../api/client";
import "./loupe.css";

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

export { Compare } from "./Compare";
export { Cull } from "./Cull";
export { Loupe } from "./Loupe";
export { Survey } from "./Survey";
