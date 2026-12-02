#!/usr/bin/env bash
# Rebuilds assets/geonames/cities5000.tsv.gz from the GeoNames dump (CC BY 4.0).

set -euo pipefail
usage="usage: $0 <empty work dir>   (GEONAMES_ACCEPT_NEW=1 prints new pins instead of failing)"

BASE=https://download.geonames.org/export/dump
# GeoNames regenerates these files daily, so a newer download will not match: re-pin then.
PINNED_DATE=2026-12-02
declare -A PINNED=(
  [cities5000.zip]=4dda62ba92917347fedac9525363c17eb77904b9fbad5cf4c29be332b6aa130b
  [admin1CodesASCII.txt]=2e4867f5397acb056ea26377601b57af37cb4c81399770225018e9e439e91ad3
  [countryInfo.txt]=79f8f59ea01cbb40438bf1856dd6c2ff201f03f8fc72d0530b2646aaf603ef04
)

work=${1:?$usage}
repo=$(cd "$(dirname "$0")/.." && pwd)
out="$repo/assets/geonames/cities5000.tsv.gz"
mkdir -p "$work"
cd "$work"

for f in "${!PINNED[@]}"; do
  curl --proto '=https' --tlsv1.2 -fsS -o "$f" "$BASE/$f"
  sum=$(sha256sum "$f" | cut -d' ' -f1)
  if [[ $sum != "${PINNED[$f]}" ]]; then
    if [[ ${GEONAMES_ACCEPT_NEW:-0} == 1 ]]; then
      echo "new pin: [$f]=$sum"
    else
      echo "$f: sha256 $sum does not match the pin from $PINNED_DATE" >&2
      echo "GeoNames rebuilds its dump daily; check the file, then rerun with GEONAMES_ACCEPT_NEW=1 and update the pins." >&2
      exit 1
    fi
  fi
done

rm -rf cities && mkdir cities
unzip -q -o cities5000.zip cities5000.txt -d cities

# Countries and first-level divisions used by at least one kept city, then the cities.
# Neighbourhoods (PPLX) and historical or abandoned places are left out.
LC_ALL=C awk -F'\t' -v date="$PINNED_DATE" '
  FILENAME ~ /countryInfo/ { if ($0 !~ /^#/ && $1 != "") country[$1] = $5; next }
  FILENAME ~ /admin1/ { admin[$1] = $2; next }
  $8 ~ /^PPL(X|H|Q|W|CH)$/ { next }
  {
    key = $9 "." $11
    if ($9 in country) usedc[$9] = 1
    if (key in admin) useda[key] = 1; else $11 = ""
    printf "%.4f\t%.4f\t%s\t%s\t%s\n", $5, $6, $2, $9, $11 > "cities.rows"
  }
  END {
    print "# Negative Room places v1: GeoNames cities5000 of " date ", CC BY 4.0, https://www.geonames.org/" > "head.rows"
    for (c in usedc) printf "C\t%s\t%s\n", c, country[c] > "countries.rows"
    for (a in useda) printf "A\t%s\t%s\n", a, admin[a] > "admin.rows"
  }
' countryInfo.txt admin1CodesASCII.txt cities/cities5000.txt

LC_ALL=C sort -o countries.rows countries.rows
LC_ALL=C sort -o admin.rows admin.rows
LC_ALL=C sort -t$'\t' -k4,4 -k5,5 -k3,3 -o cities.rows cities.rows
cat head.rows countries.rows admin.rows cities.rows | gzip -9n > "$out"
echo "wrote $out ($(wc -l < cities.rows) places, $(stat -c %s "$out") bytes)"
sha256sum "$out"
