#!/usr/bin/env bash
# Builds forza-speedo.dll from the source fetch.sh fetched, with its author's own command (its build.cmd): MinGW-w64
# g++, C++17, linked statically. Puts forza-speedo.dll and its LICENSE.txt in mods/forza-speedo/build/.
#   bash mods/forza-speedo/build.sh <folder>
# CXX picks the compiler; by default g++ on Windows (GitHub's Windows images carry MinGW-w64) and
# x86_64-w64-mingw32-g++ elsewhere.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
src="${1:?usage: build.sh <folder>}"
# In Git Bash on Windows (CI passes $RUNNER_TEMP, a D:\ path), use the path's POSIX form.
if command -v cygpath >/dev/null 2>&1; then src="$(cygpath -u "$src")"; fi
cxx="${CXX:-}"
if [ -z "$cxx" ]; then
    case "$(uname -s)" in
        MINGW* | MSYS* | CYGWIN*) want="g++" ;;
        *) want="x86_64-w64-mingw32-g++" ;;
    esac
    if command -v "$want" >/dev/null 2>&1; then
        cxx="$want"
    else
        for d in /c/mingw64/bin /c/msys64/mingw64/bin /c/msys64/ucrt64/bin; do
            if [ -x "$d/g++.exe" ]; then cxx="$d/g++.exe"; break; fi
        done
    fi
fi
[ -n "$cxx" ] || { echo "MinGW-w64 g++ was not found: install it or set CXX" >&2; exit 1; }
"$cxx" --version | head -n 1
mkdir -p "$here/build"
"$cxx" -O2 -std=c++17 -shared -static -Wall -Wextra -o "$here/build/forza-speedo.dll" "$src/src/forza_speedo.cpp" \
    -lgdiplus -lgdi32 -luser32
[ "$(head -c 2 "$here/build/forza-speedo.dll")" = "MZ" ] || { echo "forza-speedo.dll is not a Windows DLL" >&2; exit 1; }
cp "$src/LICENSE" "$here/build/LICENSE.txt"
echo "Built $here/build/forza-speedo.dll"
