#!/usr/bin/env bash
# LarpCity V2's font library: fetches the fifteen families of fonts/files.txt (SIL Open Font
# License 1.1) from google/fonts at the pinned commit into <folder>, checks each file's SHA-256,
# and puts fonts/README.txt beside them. No font is kept in this repository.
#   bash fonts/fetch.sh <folder>
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
dest="${1:?usage: fetch.sh <folder>}"
commit="0971bed9ebd93c249db44ee5a31ec097da47fe24"
base="https://raw.githubusercontent.com/google/fonts/$commit/ofl"
mkdir -p "$dest"
count=0
while read -r folder file name sum; do
    case "$folder" in ''|'#'*) continue ;; esac
    # (Brackets and commas of the variable fonts' names, escaped in the address.)
    path="$(printf '%s' "$file" | sed -e 's/\[/%5B/g' -e 's/\]/%5D/g' -e 's/,/%2C/g')"
    curl -fsSL --retry 3 -o "$dest/$name" "$base/$folder/$path"
    got="$(sha256sum "$dest/$name" | cut -d' ' -f1)"
    if [ "$got" != "$sum" ]; then
        echo "$name: SHA-256 $got, expected $sum" >&2
        rm -f "$dest/$name"
        exit 1
    fi
    count=$((count + 1))
done < "$here/files.txt"
cp "$here/README.txt" "$dest/README.txt"
echo "$count files of the font library (google/fonts $commit) are in $dest"
