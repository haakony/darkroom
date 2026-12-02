#!/usr/bin/env bash

# Downloads the face models (YuNet, MIT; SFace, Apache-2.0) from the official OpenCV zoo
# into models/ (or the folder given), checking each file against its pinned SHA-256.
set -euo pipefail
usage="usage: $0 [target dir, default <repo>/models]"

# opencv/opencv_zoo main at the time of pinning; files are Git LFS objects.
COMMIT=48b10fa505aeb51fbd127fc60a5c660040e823b7
BASE=https://media.githubusercontent.com/media/opencv/opencv_zoo/$COMMIT/models
declare -A SOURCE=(
  [face_detection_yunet_2023mar.onnx]=face_detection_yunet
  [face_recognition_sface_2021dec.onnx]=face_recognition_sface
)
# Equal to the LFS pointers' oids at $COMMIT.
declare -A PINNED=(
  [face_detection_yunet_2023mar.onnx]=8f2383e4dd3cfbb4553ea8718107fc0423210dc964f9f4280604804ed2552fa4
  [face_recognition_sface_2021dec.onnx]=0ba9fbfa01b5270c96627c4ef784da859931e02f04419c829e83484087c34e79
)

[[ ${1:-} == -h || ${1:-} == --help ]] && { echo "$usage"; exit 0; }
repo=$(cd "$(dirname "$0")/.." && pwd)
out=${1:-$repo/models}
mkdir -p "$out"

for f in "${!PINNED[@]}"; do
  dest="$out/$f"
  if [[ -f $dest ]] && [[ $(sha256sum "$dest" | cut -d' ' -f1) == "${PINNED[$f]}" ]]; then
    echo "$f: already present"
    continue
  fi
  tmp="$dest.part"
  curl --proto '=https' --tlsv1.2 -fsSL --retry 3 -o "$tmp" "$BASE/${SOURCE[$f]}/$f"
  sum=$(sha256sum "$tmp" | cut -d' ' -f1)
  if [[ $sum != "${PINNED[$f]}" ]]; then
    rm -f "$tmp"
    echo "$f: sha256 $sum does not match the pin ${PINNED[$f]}" >&2
    exit 1
  fi
  mv "$tmp" "$dest"
  echo "$f: ok ($(stat -c %s "$dest") bytes)"
done
echo "models in $out (licences: assets/models/LICENSES.txt)"
