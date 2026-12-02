# Round: develop UI, map + import UI, people core

Three implementers work in parallel from the commit that adds this file. The user set a goal to
finish the whole plan and left design decisions to us; every report lists its design calls.
The core APIs they build on are documented in the M3 (`m3.md` + the image implementer's notes
below), M4 and M5 reports summarised here. Amendments go at the end.

## Ownership

| Implementer | Owns | Must not touch |
|---|---|---|
| develop | `app/ui/src/develop/` (replace the stubs `index.tsx`, `ExportDialog.tsx`; own CSS) | other `app/` folders except "Edits I need"; `crates/` |
| mapimport | `app/ui/src/map/`, `app/ui/src/import/` (replace stubs), `app/ui/src/org/SmartEditor.tsx`, `app/ui/src/org/smart.ts`, `app/ui/src/org/useStacks.ts`, `app/ui/src/api/client.ts`; core: `crates/nr-catalog/src/view.rs` filter additions listed below, `nr-index` `RootInfo.online`; `app/package.json` (adds `maplibre-gl`) | `app/ui/src/develop/`, `crates/nr-image`, faces code |
| faces | new `crates/nr-faces/`; `crates/nr-catalog/src/people.rs` (new) + its migration (append after the last entry); `crates/nr-server/src/people.rs` + one `.merge` line; a small hook in the `nr-index` background pass; `Filter.person` in `view.rs` (one field + one check in `keeper()`) | `app/` |

`App.tsx`, `useKeys.ts`, `loupe/index.ts` and `styles.css` belong to the lead: list needed changes
under "Edits I need". `ViewerProps` now has optional `spec` and `onSpec` (the library view spec and
its setter) for viewers that filter. Modes: D = develop, M = map (mounted like the loupe viewers).
Ctrl+Shift+E opens `ExportDialog` with the target photo ids; Ctrl+Shift+I opens `ImportDialog`.

## Develop UI (develop implementer)

User's pick, verbatim: "slider from a and filmstrip form b" — the full slider panel in Lightroom
order (white balance, tone, presence, HSL, then LUT with strength), plus a strip of live LUT
previews under the photo. Also: histogram, before/after (`\`), crop and straighten tool (R),
history panel with restore, presets panel (apply, save current, delete), copy/paste settings
(Ctrl+Shift+C / Ctrl+Shift+V, paste merges), sync to the selection, virtual copy (Ctrl+'),
LUT import (from a file path; Electron has `window.nr.pickFile`), reset. Edits save by themselves
(debounced PUT; a slider drag is one history step and one Ctrl+Z, per the core's 2 s merge).
Renders: one `/api/render` in flight per photo, newest wins; render at the photo pane's device
pixel size up to 2048; the LUT strip renders at about 160 px. Export dialog: format, quality, long
edge, folder (picker or typed absolute path), name template with tokens, metadata choice, progress
from `{"type":"export"}` events, never overwrites (the core adds -2, -3).

Core API (from the image implementer): edit doc keys `v, wb{temp,tint}, exposure, contrast,
highlights, shadows, whites, blacks, curve[[x,y]], hsl{hue[8],sat[8],lum[8]} (red, orange, yellow,
green, aqua, blue, purple, magenta), vibrance, saturation, lut{id,strength,space}|null,
crop{x,y,w,h,angle}|null (0..1 of the upright image, angle degrees clockwise), sharpen{amount
0..150, radius 0.5..3}, nr{luma,color 0..100}`. `GET/PUT /api/photos/{id}/edit` (PUT
`{doc,label?}` -> `{edit_ver, thumb_ver, changed, label, doc}`, then a `thumb` event);
`POST /api/render {id, doc, edge?, before?}` -> JPEG + `x-nr-histogram` (3x64 u16 LE base64,
max 65535) + `x-nr-size`; first render of a photo decodes its proxy (0.25–0.7 s).
`GET /api/photos/{id}/history`, `POST .../history/{n}/restore`; undo/redo reply
`{kind:"edit", changed:[[id, edit_ver]]}`. Presets `GET/POST /api/presets`, `PATCH/DELETE
/api/presets/{id}`; `POST /api/edits/apply {ids, doc, mode, label?}` -> `{job, count, changed}` with
`{"type":"job","kind":"apply"}` events. LUTs `GET /api/luts` (built-ins ids 1–6),
`POST /api/luts {path}`, `DELETE /api/luts/{id}`. Virtual copies `POST/DELETE
/api/photos/{id}/virtual`; `PhotoInfo.edit_ver`, `master`. Export `POST /api/export {ids, format,
quality?, long_edge?, folder, name?, metadata?}` -> `{job}`; events `{"type":"export",...}`.

## Map, import and M2 follow-ups (mapimport implementer)

Map (M5 plan): MapLibre GL (`maplibre-gl` npm, BSD-3) view of the current library filter with
core clusters (`POST /api/geo/clusters {filter, z, bbox}` -> `{z,total,unplaced,clusters:[{lat,lon,
count,id?,sample,bbox}]}`), cluster thumbnails from `sample`, click a cluster to filter the library to
its `bbox`, drag photos (from a filmstrip of the current view or the "unplaced" list) onto the map to
place them (`POST /api/geo/place {ids, lat, lon}`; `GET /api/geo/lookup` previews the place name),
undo works (`kind:"gps"`). Tile style URL is a setting (add `map_style` to `/api/settings` in
`crates/nr-server/src/settings.rs` — allowed for this one field), default OpenFreeMap
`https://tiles.openfreemap.org/styles/liberty` (no key; say clearly in the UI when tiles can't
load offline). Attribution: OpenStreetMap/OpenFreeMap credit plus "Place names: GeoNames
(geonames.org), CC BY 4.0". `PhotoInfo.place` shows in the info panel.
Lightroom import dialog (M4): path (picker/typed), dry run first showing the summary
(`POST /api/import/lrcat {path, dry_run}`, poll `GET /api/import/lrcat/{job}`, job events), then
"Import" for real, then a result summary (unknown labels, skipped smart collections, unmapped
files, virtual copies not imported).
M2 follow-ups the m2-ui implementer asked for: `Filter.stack: Option<u32>` (members of one
stack, top first) replacing the unfold heuristic in `useStacks.ts`; smart editor rules for capture
date range (`time_min/max` exist), camera (`Filter.camera` substring or exact — add it),
keyword is not (`Filter.keywords_not`), and "match any" if you can express it cleanly in `Filter`
(else leave "all" only and say so); `RootInfo.online: bool`; a `"missing"` view extra.

## Faces (faces implementer, M6 core)

Plan: "On-device face detection and grouping in the background with licence-clean models
(YuNet + SFace from the OpenCV zoo), then name, merge and confirm in a People view; people become
a search filter." Build: model fetch script with pinned SHA-256 (models into a gitignored
`models/` folder; record licences in `assets/models/LICENSES.txt`), inference in Rust (prefer
pure-Rust `tract-onnx` if it runs both models; otherwise `ort` — justify), a background pass over
photos (lowest priority, resumable, skips virtual copies; uses the preview tier image), face
boxes + 128-d embeddings stored in the catalog, incremental clustering into unnamed groups,
API: `GET /api/people` (named and unnamed groups with counts and a cover face), `GET
/api/people/{id}/faces`, `POST /api/people {name, faces}` / rename / merge / move faces / reject
face ("not a face" / "not this person"), `GET /api/faces/{id}/crop` (JPEG crop), progress events
`{"type":"job","kind":"faces",...}`, `Filter.person`, `PhotoInfo.people`. The People view UI comes
in the next round.

## Environments

| | Core port | Vite port | Scratch |
|---|---|---|---|
| develop | 47710 | 5774 | `<scratch>/w-dev` |
| mapimport | 47720 | 5775 | `<scratch>/w-map` |
| faces | 47730 | — | `<scratch>/w-faces` |

`<scratch>` = `/tmp/claude-1000/-home-hawk--claude-spares-spare-cnwOug/de449e27-34e1-4fd5-88a7-3960195f3445/scratchpad`.
Index real folders only with `NR_XMP_WRITE=0`; never write in `~/Pictures` or `~/Downloads`
(check with a marker file); exports only into scratch. Never open visible windows: offscreen
Electron shot mode for screenshots (`NR_SHOT`, `NR_SHOT_SIZE`, `NR_SHOT_JS`, `NR_SHOT_HASH`).

## Amendments

(none yet)
