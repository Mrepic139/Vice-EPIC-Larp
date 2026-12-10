#!/usr/bin/env bash
# Kerosene with LarpCity's fixes: fetches Kerosene's source (MIT, ACDevkit) at the pinned commit, checks it is that
# commit, and applies patches/*.patch in order. Then build.bat (Windows, MSVC) builds Kerosene.asi from it.
#   bash mods/kerosene-larpcity/fetch.sh <folder>
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
dest="${1:?usage: fetch.sh <folder>}"
repo="https://github.com/ACDevkit/Kerosene.git"
commit="cfaa42191c9370c42a05fe49a65b30aed38ccb33"  # 0.10.1-alpha, the version the launcher's Get Kerosene installs
rm -rf "$dest"
git init -q "$dest"
# The patches are LF, as Kerosene's sources are in its repository: no line-ending conversion on Windows.
git -C "$dest" config core.autocrlf false
git -C "$dest" fetch -q --depth 1 "$repo" "$commit"
git -C "$dest" -c advice.detachedHead=false checkout -q FETCH_HEAD
got="$(git -C "$dest" rev-parse HEAD)"
[ "$got" = "$commit" ] || { echo "fetched $got, expected $commit" >&2; exit 1; }
for p in "$here"/patches/*.patch; do
    git -C "$dest" apply --whitespace=nowarn "$p"
    echo "applied $(basename "$p")"
done
echo "Kerosene $commit with LarpCity's fixes is in $dest"
