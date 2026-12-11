#!/usr/bin/env bash
# Builds nocrashcam.asi from the source fetch.sh fetched, the way its author builds it: Rust 1.98.1 (its
# rust-toolchain.toml), cargo build --release --locked (its Cargo.lock: windows-sys only), the DLL named .asi.
# Puts nocrashcam.asi and its LICENSE.txt in mods/nocrashcam/build/.
#   bash mods/nocrashcam/build.sh <folder> [target]
# target: x86_64-pc-windows-msvc (the default, as CI builds it) or x86_64-pc-windows-gnu (MinGW, on Linux).
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
src="${1:?usage: build.sh <folder> [target]}"
# In Git Bash on Windows (CI passes $RUNNER_TEMP, a D:\ path), use the path's POSIX form.
if command -v cygpath >/dev/null 2>&1; then src="$(cygpath -u "$src")"; fi
target="${2:-x86_64-pc-windows-msvc}"
toolchain="1.98.1"
rustup toolchain install "$toolchain" --profile minimal --target "$target" --no-self-update
(cd "$src" && cargo "+$toolchain" build --release --locked --target "$target" --target-dir "$src/target")
mkdir -p "$here/build"
cp "$src/target/$target/release/nocrashcam.dll" "$here/build/nocrashcam.asi"
cp "$src/LICENSE" "$here/build/LICENSE.txt"
echo "Built $here/build/nocrashcam.asi"
