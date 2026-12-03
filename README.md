# Negative Room

A photo library and light editor for Windows, macOS and Linux, built for libraries of up to a million photos.

- `crates/nr-catalog`: SQLite catalog plus an in-memory column index that filters and sorts 1M photos in a few milliseconds.
- `crates/nr-server`: the `nr-core` binary, a loopback HTTP server holding the catalog and doing all image work.
- `app/ui`: React + Vite interface. `app/electron`: the desktop shell that starts `nr-core`.
- `tools/gen-catalog`: builds synthetic catalogs and times views against them.
- `assets/geonames`: offline place names from GeoNames (CC BY 4.0, see its `LICENSE.txt`); rebuilt by `tools/fetch-geonames.sh`.

## Development

HEIC support links libheif: `libheif-dev` and `pkg-config` on Linux (`dnf install libheif-devel` on Fedora),
`brew install libheif pkg-config` on macOS, vcpkg `libheif` with `VCPKG_ROOT` set on Windows.
Build with `--no-default-features` on `nr-index` to leave HEIC out.

```bash
cargo build --release -p nr-server -p gen-catalog
./target/release/gen-catalog make /tmp/nr-1m 1000000
./target/release/gen-catalog bench /tmp/nr-1m
```

Browser development: run the core on a fixed port, then Vite (it proxies `/api` with the dev token).

```bash
NR_TOKEN=devtoken ./target/release/nr-core --catalog /tmp/nr-1m --port 47100
```

```bash
npm --prefix app install && npm --prefix app run dev
```

Desktop shell: `NR_CATALOG=/tmp/nr-1m npm --prefix app start`.
Scroll benchmark (offscreen, prints frame times): `NR_BENCH=1 NR_CATALOG=/tmp/nr-1m npm --prefix app start`.

Tests: `cargo test --workspace` and `npm --prefix app test`.

Real photos: add a folder from the app's left panel (it is only read, never changed), or
`curl -H 'x-nr-token: devtoken' -H 'content-type: application/json' -d '{"path":"/home/me/Pictures"}' http://127.0.0.1:47100/api/roots`.

## Installers

`tools/fetch-models.sh` (once, for People), then `tools/package.sh` builds the release core, the UI and the
shell and runs electron-builder (`app/electron-builder.yml`) for the current platform into `app/release/`:
AppImage, deb and rpm on Linux, an NSIS installer (x64) on Windows, a dmg on macOS (one per architecture,
built on that architecture). Arguments go to electron-builder, e.g. `tools/package.sh --linux deb` or
`tools/package.sh --mac --x64`. `NR_SKIP_CORE=1` reuses an existing `target/release/nr-core`.

- Linux: the rpm target needs `rpmbuild`, and electron-builder's bundled fpm needs `libcrypt.so.1`
  (`libxcrypt-compat` on Fedora). nr-core links the system libheif: the deb depends on `libheif1`, the rpm on
  `libheif.so.1`, and the AppImage needs libheif installed (HEVC decoding comes from the distribution's libheif plugins).
- Windows: run the script from Git Bash, or by hand in PowerShell:
  `cargo build --release --locked -p nr-server`, then in `app/`: `npm ci; npm run build:ui; npm run build:electron`,
  copy `..\target\release\nr-core.exe` and `ui\dist` (as `ui`) and the `models` folder into `app\stage\resources`,
  and run `npx electron-builder --config electron-builder.yml --publish never`.
- macOS: needs `brew install libheif pkg-config dylibbundler`; the script copies Homebrew's libheif into the
  app (`Resources/lib`) and signs ad hoc when no Developer ID is configured.

Unsigned builds work but warn: Windows SmartScreen shows "Windows protected your PC" (More info, then Run anyway),
and macOS refuses to open the app on first launch (right-click Open, or System Settings, Privacy & Security, Open Anyway).
To sign later, set `CSC_LINK` (a base64 or path to the .p12/.pfx certificate) and `CSC_KEY_PASSWORD` for
electron-builder; on macOS add `APPLE_ID`, `APPLE_APP_SPECIFIC_PASSWORD` and `APPLE_TEAM_ID` to notarize. In CI these
are the repository secrets of the same names, already passed to the packaging job, which builds and uploads the
installers for every push (not for pull requests).

The installed app keeps its catalog (database, thumbnails, previews, settings) in its user-data folder:
`~/.config/negative-room/catalog` on Linux, `%APPDATA%\negative-room\catalog` on Windows and
`~/Library/Application Support/negative-room/catalog` on macOS, the same folder `npm --prefix app start` uses.
`NR_CATALOG=<dir>` points it elsewhere. Uninstalling leaves the catalog in place. Only one copy of the app
(installed or from source) runs per user-data folder; opening it again focuses the window.
