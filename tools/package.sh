#!/usr/bin/env bash

# Builds the release core, the UI and the shell, then the installers for this platform into
# app/release/. Extra arguments go to electron-builder, e.g. `--linux deb` or `--mac --x64`.
set -euo pipefail
repo=$(cd "$(dirname "$0")/.." && pwd)
app=$repo/app
stage=$app/stage/resources
case "$(uname -s)" in
  Linux) os=linux exe=nr-core ;;
  Darwin) os=mac exe=nr-core ;;
  MINGW* | MSYS* | CYGWIN*) os=win exe=nr-core.exe ;;
  *) echo "unsupported platform $(uname -s)" >&2; exit 1 ;;
esac

if [[ ${NR_SKIP_CORE:-0} != 1 ]]; then
  (cd "$repo" && cargo build --release --locked -p nr-server)
fi
cd "$app"
# npm writes node_modules/.package-lock.json on install; an older one means stale packages.
[[ node_modules/.package-lock.json -nt package-lock.json ]] || npm ci
npm run build:ui
npm run build:electron

rm -rf "$app/stage"
mkdir -p "$stage"
cp "$repo/target/release/$exe" "$stage/$exe"
cp -R "$app/ui/dist" "$stage/ui"
# Release builds keep line tables for backtraces; installers do without them.
case $os in
  linux) strip --strip-debug "$stage/$exe" ;;
  mac) strip -S "$stage/$exe" ;;
esac
if [[ $os == mac ]]; then
  # Homebrew's libheif and its dependencies go into resources/lib with @executable_path ids.
  if otool -L "$stage/$exe" | grep -qE '/(opt/homebrew|usr/local)/'; then
    command -v dylibbundler >/dev/null || { echo "brew install dylibbundler: nr-core links Homebrew libraries" >&2; exit 1; }
    dylibbundler -of -cd -b -x "$stage/$exe" -d "$stage/lib" -p @executable_path/lib/
  fi
fi

models=${NR_MODELS_SRC:-$repo/models}
if [[ -f $models/face_detection_yunet_2023mar.onnx && -f $models/face_recognition_sface_2021dec.onnx ]]; then
  mkdir -p "$stage/models"
  cp "$models"/*.onnx "$stage/models/"
  cp "$repo/assets/models/LICENSES.txt" "$stage/models/" 2>/dev/null || true
else
  echo "warning: no face models in $models (tools/fetch-models.sh); the installers will ship without People" >&2
fi

# CI passes missing secrets as empty strings; electron-builder reads an empty CSC_LINK as a path.
for v in CSC_LINK CSC_KEY_PASSWORD CSC_NAME APPLE_ID APPLE_APP_SPECIFIC_PASSWORD APPLE_TEAM_ID; do
  [[ -n ${!v:-} ]] || unset "$v"
done
args=(--config electron-builder.yml --publish never)
# Without a Developer ID, sign ad hoc so the app still opens on Apple silicon (with a warning).
if [[ $os == mac && -z ${CSC_LINK:-}${CSC_NAME:-} ]]; then
  export CSC_IDENTITY_AUTO_DISCOVERY=false
  args+=(-c.mac.identity=- -c.mac.hardenedRuntime=false)
fi
# fpm (deb, rpm) runs a bundled Ruby that needs libcrypt.so.1 (libxcrypt-compat on Fedora).
if [[ $os == linux && $# -eq 0 ]] && ! ldconfig -p | grep -q 'libcrypt\.so\.1 '; then
  echo "note: libcrypt.so.1 is missing, so only the AppImage is built (sudo dnf install libxcrypt-compat for deb and rpm)" >&2
  args+=(--linux AppImage)
fi
npx --no-install electron-builder "${args[@]}" "$@"

echo "installers in $app/release:"
find "$app/release" -maxdepth 1 -type f \( -name '*.AppImage' -o -name '*.deb' -o -name '*.rpm' -o -name '*.exe' -o -name '*.dmg' \) \
  -exec ls -la {} \;
