#!/usr/bin/env bash
# nocrashcam (AzaelMew, GPL-3.0-only): fetches its source at the pinned commit, the one LarpCity V2 read in full, and
# checks it is that commit. Then build.sh builds nocrashcam.asi from it, unchanged.
#   bash mods/nocrashcam/fetch.sh <folder>
set -euo pipefail
dest="${1:?usage: fetch.sh <folder>}"
repo="https://github.com/AzaelMew/nocrashcam.git"
commit="cdeea37170e6c4f9da3d05d70e9c671737987cc2"
rm -rf "$dest"
git init -q "$dest"
git -C "$dest" fetch -q --depth 1 "$repo" "$commit"
git -C "$dest" -c advice.detachedHead=false checkout -q FETCH_HEAD
got="$(git -C "$dest" rev-parse HEAD)"
[ "$got" = "$commit" ] || { echo "fetched $got, expected $commit" >&2; exit 1; }
echo "nocrashcam $commit is in $dest"
