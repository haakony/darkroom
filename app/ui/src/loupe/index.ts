import type { MarkChange, ViewData, ViewSpec } from "../api/client";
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
  /** The library view spec and a setter, for viewers that filter (map). */
  spec?: ViewSpec;
  onSpec?(next: ViewSpec): void;
}

export { Compare } from "./Compare";
export { Cull } from "./Cull";
export { Loupe } from "./Loupe";
export { Survey } from "./Survey";
