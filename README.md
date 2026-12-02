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
