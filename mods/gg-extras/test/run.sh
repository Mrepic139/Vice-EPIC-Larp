#!/usr/bin/env bash
# The GG Extras tests without Windows: the arithmetic (feel_math_test.cpp) with the host compiler and with MinGW, and
# GG-Extras.asi itself in a made-up world (host.cpp with fakehook.cpp as its ViceHook), run under Wine: as larp with
# GG Engine version 4 and stock Kerosene, as version 3, and with the LarpCity bridge (fakekerosene.cpp as Kerosene.asi).
#   bash mods/gg-extras/test/run.sh [build folder]
set -euo pipefail
cd "$(dirname "$0")/.."
out="${1:-build-mingw}"
mkdir -p "$out/test"
warn="-std=c++17 -O2 -Wall -Wextra -pedantic -Werror"
if command -v g++ >/dev/null; then
    g++ $warn test/feel_math_test.cpp -o "$out/test/feel_math_test"
    "$out/test/feel_math_test" | tail -n 1
fi
mingw="x86_64-w64-mingw32-g++"
$mingw $warn -static test/feel_math_test.cpp -o "$out/test/feel_math_test.exe"
bash build-mingw.sh "$out" >/dev/null
$mingw -std=c++17 -O2 -Wall -Wextra -shared -static test/fakehook.cpp -o "$out/test/ViceHook.dll"
$mingw -std=c++17 -O2 -Wall -Wextra -shared -static -I. -Ithird_party test/fakekerosene.cpp -o "$out/test/Kerosene.asi"
$mingw -std=c++17 -O2 -Wall -Wextra -static -Ithird_party -I../../include test/host.cpp -o "$out/test/host.exe"
run="${WINE:-wine}"
case "$(uname -s)" in MINGW* | MSYS* | CYGWIN*) run="" ;; esac
if [ -n "$run" ] && ! command -v "$run" >/dev/null; then
    echo "Built; Wine is not here, so the Windows tests were not run."
    exit 0
fi
export WINEDEBUG="${WINEDEBUG:--all}"
$run "$out/test/feel_math_test.exe" | tail -n 1
show() { grep -v '^ok' || true; }
$run "$out/test/host.exe" "$out/test" "$out/GG-Extras.asi" | show
$run "$out/test/host.exe" "$out/test" "$out/GG-Extras.asi" v3 | show
$run "$out/test/host.exe" "$out/test" "$out/GG-Extras.asi" bridge | show
