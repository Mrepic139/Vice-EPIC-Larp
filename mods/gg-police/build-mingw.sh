#!/usr/bin/env bash
# Cross-build check of GG-Police.asi with MinGW-w64 (Linux or MSYS2). The release build is MSVC (build.bat, CI);
# this one is for compiling and linking without Windows.
set -euo pipefail
cd "$(dirname "$0")"
out="${1:-build-mingw}"
mkdir -p "$out"
x86_64-w64-mingw32-dlltool -d ../gg-extras/third_party/ViceHook-imports.def -l "$out/libViceHook.a"
x86_64-w64-mingw32-g++ -std=c++17 -O2 -Wall -Wextra -shared -static -static-libgcc -static-libstdc++ \
  -I../gg-extras -I../gg-extras/third_party -I../../include gg_police.cpp -o "$out/GG-Police.asi" "$out/libViceHook.a"
echo "Built $out/GG-Police.asi"
