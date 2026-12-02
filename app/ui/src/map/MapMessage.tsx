import { useState } from "react";
import { DEFAULT_MAP_STYLE, saveMapStyle } from "../api/client";
import type { MapProblem } from "./useMap";

/** The host a style URL loads from, for the explanation. */
export function styleHost(style: string): string {
  try {
    return new URL(style).host || style;
  } catch {
    return style || "the map style server";
  }
}

/** What went wrong with the map background, in plain words, without links. */
export function problemText(problem: Exclude<MapProblem, null>, style: string): { title: string; body: string } {
  const host = styleHost(style);
  const setting = `The style is the "Map style" setting (map_style); use Map style… above to change it.`;
  switch (problem) {
    case "webgl":
      return {
        title: "The map can't be drawn here",
        body: "This window has no WebGL, which the map needs. The photo strip still works; placing photos by dragging needs the map.",
      };
    case "style":
      return {
        title: "The map didn't load",
        body: `The map comes from ${host} over the internet, and it could not be reached. ${setting} Photo clusters still work on the blank map.`,
      };
    case "tiles":
      return {
        title: "Map tiles aren't loading",
        body: `Tiles come from ${host} over the internet; check the connection. ${setting}`,
      };
  }
}

export function MapMessage({ problem, style }: { problem: Exclude<MapProblem, null>; style: string }) {
  const t = problemText(problem, style);
  return (
    <div className={`mp-message ${problem}`} role="status">
      <div className="mp-message-title">{t.title}</div>
      <div>{t.body}</div>
    </div>
  );
}

interface EditorProps {
  style: string;
  onSaved(style: string): void;
  onClose(): void;
  onError(e: unknown): void;
}

/** Inline editor for the `map_style` setting: a MapLibre style URL, blank for the default. */
export function StyleEditor({ style, onSaved, onClose, onError }: EditorProps) {
  const [value, setValue] = useState(style);
  const save = (v: string) => saveMapStyle(v.trim()).then(onSaved, onError);
  return (
    <form
      className="mp-style"
      onSubmit={(e) => (e.preventDefault(), save(value))}
      onKeyDown={(e) => (e.stopPropagation(), e.key === "Escape" && onClose())}
    >
      <label className="dim" htmlFor="mp-style-url">
        Map style URL
      </label>
      <input id="mp-style-url" autoFocus value={value} spellCheck={false} onChange={(e) => setValue(e.target.value)} />
      <button type="submit">Save</button>
      <button type="button" title={DEFAULT_MAP_STYLE} onClick={() => save("")}>
        Default
      </button>
      <button type="button" onClick={onClose}>
        Cancel
      </button>
    </form>
  );
}
