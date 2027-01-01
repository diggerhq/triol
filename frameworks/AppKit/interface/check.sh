#!/bin/sh
# U01-3: AppKit core interface declarations. Host check, compile-only.
# Needs clang, python3 and git (fetches the pinned sibling commits if absent).
# Run from anywhere inside the repository.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../../.." && pwd)
cd "$here"
out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT
CC=${CC:-clang}
# Apple-target column: the arm64 Mach-O profile, freestanding (no SDK, no libc).
# matrix/libc holds test-only prototypes for the few libc calls the matrix
# sources make; it is searched last, after the compiler's own freestanding headers.
APPLE=${APPLE_CC:-$CC}
W="-Qunused-arguments -Wall -Wextra -Werror -ferror-limit=0"
INC="$here/include"
HEADERS="include/AppKit/NSResponder.h include/AppKit/NSEvent.h include/AppKit/NSView.h include/AppKit/NSWindow.h include/AppKit/NSApplication.h"

syn() { # syn host|apple <args...>
    col=$1; shift
    if [ "$col" = apple ]; then
        $APPLE -x objective-c -fsyntax-only $W -target arm64-apple-macos11 -ffreestanding -nostdlibinc "$@" -idirafter "$here/matrix/libc"
    else
        $CC -x objective-c -fsyntax-only $W "$@"
    fi
}

# 1. Headers alone, each on its own and via the umbrella, both columns.
for h in AppKit AppKitDefines NSResponder NSEvent NSView NSWindow NSApplication; do
    for col in host apple; do
        printf '#import <AppKit/%s.h>\n#import <AppKit/%s.h>\n' "$h" "$h" >"$out/h.m"
        syn "$col" -Itests -I"$INC" "$out/h.m"
    done
done
echo "headers: 7 x {host, arm64-apple-macos11} self-contained, idempotent"

# 2. Required surface with Apple's signatures.
for col in host apple; do syn "$col" -Itests -I"$INC" tests/required.m; done
echo "required: ticket selectors declared with matching signatures"

# 3. Enum values against the public-documentation vector (compiled and run).
python3 -I tests/gen_enums.py vectors/enums.json "$out/enums.m"
$CC -x objective-c $W -Itests -I"$INC" "$out/enums.m" -o "$out/enums"
"$out/enums"

# 4. Every declared selector, with its E04 corpus demand; pinned.
python3 -I tests/selectors.py demand "$root/research/v2-demand/ranked/selectors.tsv" $HEADERS >"$out/demand.tsv"
diff -u vectors/demand.tsv "$out/demand.tsv"
echo "demand: $(($(wc -l <vectors/demand.tsv) - 1)) selectors, $(awk -F'\t' 'NR>1 && $4==0' vectors/demand.tsv | wc -l) without E04 demand"

# 5. Compile matrix: sibling sources at pinned commits, private stubs dropped.
fetch() { # fetch <sha> <path> <dest>
    if ! git -C "$root" cat-file -e "$1^{commit}" 2>/dev/null; then
        git -C "$root" fetch -q --no-tags --depth=1 origin "$1"
    fi
    mkdir -p "$3"
    git -C "$root" archive "$1" "$2" | tar -x -C "$3" --strip-components=3
}
# row <name> <sha> <subdir> <adopt-extra-I> <apple files> -- <host files>
row() {
    name=$1 sha=$2 sub=$3 extra=$4; shift 4
    src="$out/$name/base" dst="$out/$name/adopted"
    fetch "$sha" "frameworks/AppKit/$sub" "$src"
    cp -r "$src" "$dst"
    "matrix/$name/adopt.sh" "$dst"
    apple="" host=""; side=apple
    for f in "$@"; do
        if [ "$f" = -- ]; then side=host; continue; fi
        if [ $side = apple ]; then apple="$apple $f"; else host="$host $f"; fi
    done
    # Baseline: unmodified pinned sources with their own stubs (host column).
    for f in $apple $host; do (cd "$src" && syn host -Itests -I. "$f"); done
    # Adopted: the same sources against the interface headers.
    printf '%s|%s|%s|%s|%s\n' "$name" "$FLAGS" "$extra" "$apple" "$host" >>"$out/rows"
    adopted "$name" "$FLAGS" "$extra" "$apple" "$host" "$INC" >"$out/$name.log" 2>&1 || {
        cat "$out/$name.log"; echo "matrix $name FAIL"; exit 1; }
    echo "matrix $name@$(echo "$sha" | cut -c1-7): baseline ok; adopted ok:$apple$host"
}
adopted() { # adopted <name> <flags> <extra> <apple files> <host files> <include dir>
    inc="-I$6"
    [ -n "$3" ] && inc="-I$here/matrix/$1/$3 $inc"
    for f in $4; do (cd "$out/$1/adopted" && syn apple $2 -Itests $inc -I. "$f") || return 1; done
    for f in $4 $5; do (cd "$out/$1/adopted" && syn host $2 -Itests $inc -I. "$f") || return 1; done
}
report() { # report <include dir>: one "<row> ok|FAIL" line per matrix row
    while IFS='|' read -r name flags extra apple host; do
        if adopted "$name" "$flags" "$extra" "$apple" "$host" "$1" >"$out/$name.log" 2>&1
        then echo "$name ok"; else echo "$name FAIL"; fi
    done <"$out/rows"
}
FLAGS="-Wno-incomplete-implementation"
row U01 265783f0d26299e00e3dd52f74e8d0b674789001 core shim Core.m -- tests/chain.m tests/replay.m tests/ports.m tests/root.m
FLAGS=""
row U03 63178551c43b58feb39d79eedbc1eba45898878b controls "" Controls.m -- tests/replay.m
row U07 c1519f92cdba817e3f57b85d2af1e02aa5d55a3e layout "" Layout.m -- tests/layout.m
FLAGS="-include AppKit/AppKit.h"
row U10 be094f3c23280ae90b35d9836141d9f253d8775f appearance "" Appearance.m -- Image.m Png.m tests/View.m tests/root.m tests/scene.m tests/units.m
FLAGS=""

# 6. U01's implementation gap: declared here, not yet defined in Core.m. Pinned.
(cd "$out/U01/adopted" && $CC -x objective-c -fsyntax-only -Qunused-arguments -Wincomplete-implementation \
    -Itests -I"$here/matrix/U01/shim" -I"$INC" -I. Core.m 2>&1) |
    sed -n "s/^Core.m:\([0-9]*\):[0-9]*: warning: method definition for '\([^']*\)' not found.*/\1 \2/p" >"$out/gap.raw"
while read -r line sel; do
    cls=$(sed -n "${line}s/^@implementation \([A-Za-z0-9_]*\).*/\1/p" "$out/U01/adopted/Core.m")
    echo "$cls $sel"
done <"$out/gap.raw" | sort >"$out/gaps.txt"
diff -u matrix/U01/gaps.txt "$out/gaps.txt"
echo "U01 gap: $(wc -l <matrix/U01/gaps.txt) declared selectors not yet implemented (matrix/U01/gaps.txt)"

# 7. Negative controls. Each must fail.
must_fail() { # must_fail <label> <error regex> <command...>
    label=$1 want=$2; shift 2
    if "$@" >"$out/neg.log" 2>&1; then echo "FAIL negative control passed: $label"; exit 1; fi
    if ! grep -Eq "error: .*($want)" "$out/neg.log"; then
        echo "FAIL negative control failed for another reason: $label"; cat "$out/neg.log"; exit 1
    fi
    echo "negative $label: rejected"
}
mutate() { # mutate <file> <sed> -> $out/mut/include
    rm -rf "$out/mut"; mkdir -p "$out/mut"; cp -r include "$out/mut/"
    sed -i "$2" "$out/mut/include/AppKit/$1"
    ! cmp -s "include/AppKit/$1" "$out/mut/include/AppKit/$1"
}
mutate NSEvent.h 's/NSEventTypeKeyDown = 10,/NSEventTypeKeyDown = 11,/'
python3 -I tests/gen_enums.py vectors/enums.json "$out/enums.m"
must_fail "KeyDown=11 vs enum vector" "NSEventTypeKeyDown" syn host -Itests -I"$out/mut/include" "$out/enums.m"
mutate NSView.h 's/setNeedsDisplay:(BOOL)needsDisplay/setNeedsDisplay:(NSRect)needsDisplay/'
must_fail "retyped setNeedsDisplay: vs required.m" "setNeedsDisplay" syn host -Itests -I"$out/mut/include" tests/required.m
mutate NSResponder.h '/mouseDragged:(NSEvent \*)event;/d'
must_fail "mouseDragged: removed vs required.m" "mouseDragged" syn host -Itests -I"$out/mut/include" tests/required.m
mutate NSView.h '/- (NSArray \*)subviews;/d'
(cd "$out/U07/adopted" && must_fail "subviews removed vs U07 Layout.m" "subviews" syn host -Itests -I"$out/mut/include" -I. Layout.m)
(cd "$out/U03/adopted" && must_fail "subviews removed vs U03 Controls.m" "subviews" syn host -Itests -I"$out/mut/include" -I. Controls.m)
# Per-row report: removing convertPoint:fromView: must fail U03 by name (its
# tracking loops call it); U01, U07 and U10 compile on (U10's test view only
# overrides it). required.m is deliberately not run here.
mutate NSView.h '/convertPoint:(NSPoint)point fromView:/d'
report "$out/mut/include" >"$out/report.txt"
printf 'U01 ok\nU03 FAIL\nU07 ok\nU10 ok\n' | diff -u - "$out/report.txt" || {
    echo "FAIL convertPoint:fromView: report differs"; exit 1; }
grep -Eq "error: .*convertPoint" "$out/U03.log" || { echo "FAIL U03 failed for another reason"; cat "$out/U03.log"; exit 1; }
echo "negative convertPoint:fromView: removed, per-row report: $(tr '\n' ' ' <"$out/report.txt")"
# Control for the matrix itself: U03 with only the stub swapped (its own event
# enums kept) must clash with <AppKit/NSEvent.h>, proving the headers are used.
cp -r "$out/U03/base" "$out/U03/half"
cp matrix/U03/shim/Core.h "$out/U03/half/tests/Core.h"
(cd "$out/U03/half" && must_fail "U03 duplicate NSEvent enums vs interface" "redefinition|redeclaration" syn host -Itests -I"$INC" -I. Controls.m)
echo "U01-3 interface check: PASS (compile-only; no guest, no Mac reference)"
