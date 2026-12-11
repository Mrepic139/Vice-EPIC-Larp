#!/usr/bin/env bash
# ForzaSpeedo (Suxto, GPL-3.0-or-later): fetches its source at the pinned commit, the one LarpCity V2 read in full, and
# checks it is that commit. Then build.sh builds forza-speedo.dll from it, unchanged.
#   bash mods/forza-speedo/fetch.sh <folder>
set -euo pipefail
dest="${1:?usage: fetch.sh <folder>}"
repo="https://github.com/Suxto/ForzaSpeedoVI.git"
commit="5dad5f97c553fb5533a54c89924911d86aa3d9a7"
rm -rf "$dest"
git init -q "$dest"
git -C "$dest" fetch -q --depth 1 "$repo" "$commit"
git -C "$dest" -c advice.detachedHead=false checkout -q FETCH_HEAD
got="$(git -C "$dest" rev-parse HEAD)"
[ "$got" = "$commit" ] || { echo "fetched $got, expected $commit" >&2; exit 1; }
echo "ForzaSpeedo $commit is in $dest"
