#!/usr/bin/env bash

# Downloads the face models (YuNet, MIT; SFace, Apache-2.0) from the OpenCV zoo into models/
# (or the folder given), checking pinned SHA-256s. Plain bash 3.2, for macOS.
set -euo pipefail
usage="usage: $0 [target dir, default <repo>/models]"

# opencv/opencv_zoo main at the time of pinning; files are Git LFS objects.
COMMIT=48b10fa505aeb51fbd127fc60a5c660040e823b7
BASE=https://media.githubusercontent.com/media/opencv/opencv_zoo/$COMMIT/models
# File, zoo folder, SHA-256 (equal to the LFS pointers' oids at $COMMIT).
MODELS="face_detection_yunet_2023mar.onnx face_detection_yunet 8f2383e4dd3cfbb4553ea8718107fc0423210dc964f9f4280604804ed2552fa4
face_recognition_sface_2021dec.onnx face_recognition_sface 0ba9fbfa01b5270c96627c4ef784da859931e02f04419c829e83484087c34e79"

[[ ${1:-} == -h || ${1:-} == --help ]] && { echo "$usage"; exit 0; }
repo=$(cd "$(dirname "$0")/.." && pwd)
out=${1:-$repo/models}
mkdir -p "$out"

sha256() {
  if command -v sha256sum >/dev/null; then sha256sum "$1"; else shasum -a 256 "$1"; fi | cut -d' ' -f1
}

while read -r f dir pin; do
  dest="$out/$f"
  if [[ -f $dest && $(sha256 "$dest") == "$pin" ]]; then
    echo "$f: already present"
    continue
  fi
  tmp="$dest.part"
  curl --proto '=https' --tlsv1.2 -fsSL --retry 3 -o "$tmp" "$BASE/$dir/$f"
  sum=$(sha256 "$tmp")
  if [[ $sum != "$pin" ]]; then
    rm -f "$tmp"
    echo "$f: sha256 $sum does not match the pin $pin" >&2
    exit 1
  fi
  mv "$tmp" "$dest"
  echo "$f: ok ($(wc -c <"$dest" | tr -d ' ') bytes)"
done <<<"$MODELS"
echo "models in $out (licences: assets/models/LICENSES.txt)"
