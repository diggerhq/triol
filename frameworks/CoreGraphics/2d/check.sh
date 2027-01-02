#!/bin/sh
# Q01 frameworks/CoreGraphics/2d check. Run from the repository root or here.
# Needs: a C11 compiler (cc), python3. Optional: clang (arm64-apple-macos
# layout/freestanding compile), python3 with pycairo (oracle reproducibility).
#   CC            host compiler (default cc)
#   CAIRO_PYTHON  python with pycairo (default python3 if it imports cairo)
#   Q01_BUILD     build directory (default frameworks/CoreGraphics/2d/build, git-ignored)
#   --record      also copy the grading verdicts into evidence/
set -eu
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../../.." && pwd)
cd "$root"
d=frameworks/CoreGraphics/2d
b=${Q01_BUILD:-$d/build}
cc=${CC:-cc}
record=0
[ "${1:-}" = "--record" ] && record=1
rm -rf "$b"
mkdir -p "$b/raw" "$b/neg" "$b/oracle"
flags="-std=c11 -O2 -Wall -Wextra -Werror -I$d/include -I$d/tests/stubs"

echo "== build (host, $cc)"
$cc $flags $d/src/*.c $d/tests/harness.c -lm -o "$b/harness"
$cc $flags $d/src/*.c $d/tests/unit.c -lm -o "$b/unit"
$cc $flags -c $d/tests/layout.c -o "$b/layout.o"
$cc $flags $d/src/*.c $d/tests/bench.c -lm -o "$b/bench"

echo "== unit tests (API facts, formats, state, T0 UNSUPPORTED traps)"
"$b/unit"

echo "== 60 frozen scenes vs Cairo proxy reference (E03 default tolerance)"
sha=$(sha256sum $d/scenes/scenes.txt | cut -d' ' -f1)
want=$(python3 -c "import json;print(json.load(open('$d/reference/cairo/MANIFEST.json'))['scenes_sha256'])")
if [ "$sha" != "$want" ]; then
    echo "FAIL scenes/scenes.txt ($sha) does not match the frozen reference ($want)"; exit 1
fi
"$b/harness" $d/scenes/scenes.txt "$b/raw"
python3 $d/tools/grade.py $d/reference/cairo "$b/raw" "$b/grade.json"

echo "== negative control: even-odd <-> winding swap must fail the comparator"
"$b/harness" $d/scenes/scenes.txt "$b/neg" --swap-fill-rule >/dev/null
python3 $d/tools/grade.py $d/reference/cairo "$b/neg" "$b/negative.json" --negative \
    fill_star_winding,fill_star_evenodd,nested_same_dir_evenodd,overlapping_circles_evenodd,eoclip_ring,clip_winding_ring_filled

echo "== fill rate on fixed 512x512 scenes (tests/bench.c; Cairo timed beside it when available)"
"$b/bench" "$b/perf_cg.json"
if "$b/bench" "$b/perf_nodraw.json" --no-draw >/dev/null; then
    echo "FAIL bench negative control: --no-draw passed the work guard"; exit 1
fi
echo "bench negative control: --no-draw rejected by the work guard"
py=${CAIRO_PYTHON:-python3}
if $py -c 'import cairo' 2>/dev/null; then $py $d/tools/bench_cairo.py "$b/perf_cairo.json"; else echo "SKIP Cairo timing: no python with pycairo"; fi
python3 $d/tools/perf_report.py "$b/perf_cg.json" "$b/perf_cairo.json" "$b/perf.json"

echo "== arm64-apple-macos14 freestanding compile (layout asserts + library)"
if command -v clang >/dev/null 2>&1 && echo 'int x;' | clang -target arm64-apple-macos14 -ffreestanding -x c -c - -o /dev/null 2>/dev/null; then
    cflags="-target arm64-apple-macos14 -ffreestanding -std=c11 -O2 -Wall -Wextra -Werror -I$d/include -I$d/tests/stubs"
    [ -n "${CLANG_RESOURCE_INCLUDE:-}" ] && cflags="$cflags -isystem $CLANG_RESOURCE_INCLUDE"
    clang $cflags -c $d/tests/layout.c -o "$b/layout.arm64.o"
    for f in $d/src/*.c; do clang $cflags -c "$f" -o "$b/$(basename "$f" .c).arm64.o"; done
    echo "arm64: layout asserts hold, $(ls $d/src/*.c | wc -l) sources compile"
else
    echo "SKIP arm64 compile: clang with the arm64-apple-macos target is not available"
fi

echo "== oracle reproducibility (re-render with Cairo, compare to frozen PNGs)"
py=${CAIRO_PYTHON:-python3}
if $py -c 'import cairo' 2>/dev/null; then
    $py $d/tools/oracle_cairo.py $d/scenes/scenes.txt "$b/oracle" >/dev/null
    python3 - "$d/reference/cairo" "$b/oracle" <<'EOF'
import os, sys
sys.path.insert(0, os.getcwd())
from qa.visual import compare, png
ref, new = sys.argv[1:]
bad = [n for n in sorted(os.listdir(ref)) if n.endswith(".png")
       and compare.compare(png.read(os.path.join(ref, n)), png.read(os.path.join(new, n)))["status"] != "pass"]
print(f"oracle: fresh Cairo render matches frozen reference on {60 - len(bad)}/60" + (": " + ", ".join(bad) if bad else ""))
sys.exit(1 if bad else 0)
EOF
else
    echo "SKIP oracle reproducibility: no python with pycairo (set CAIRO_PYTHON)"
fi

if [ $record = 1 ]; then
    cp "$b/grade.json" $d/evidence/grade.json
    cp "$b/negative.json" $d/evidence/negative.json
    cp "$b/perf.json" $d/evidence/perf.json
    echo "recorded evidence/grade.json, evidence/negative.json and evidence/perf.json"
fi
echo "Q01 check: PASS"
