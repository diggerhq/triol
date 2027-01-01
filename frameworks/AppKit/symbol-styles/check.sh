#!/bin/sh
# U10-4-3 host check: text style, combining and per-layer vectors, the adapter
# onto U10-4's renderer, and three negative controls. Needs a C compiler
# (clang by default; set CC) and git or curl. U10-4's renderer comes from, in
# order: $TRSYM_DIR, frameworks/AppKit/symbols/ in this tree (once U10-4
# merges), or the commit in u10-4.pin (git fetch, else a raw download), which
# must match the pinned hashes.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
repo=$(cd "$here/../../.." && pwd)
cc=${CC:-clang}
out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT
pin=$(sed -n 's/^commit //p' "$here/u10-4.pin")
files="trsym.h trsym.c glyphs.inc"

verify_pin() { # dir -> 0 if all three files match the pinned hashes
    ok=0
    for f in $files; do
        want=$(sed -n "s/^sha256 \([0-9a-f]*\) $f\$/\1/p" "$here/u10-4.pin")
        got=$(sha256sum "$1/$f" | cut -d' ' -f1)
        [ "$want" = "$got" ] || { echo "U10-4 $f differs from the pin ($got)"; ok=1; }
    done
    return $ok
}

if [ -n "${TRSYM_DIR:-}" ]; then
    src=$TRSYM_DIR; echo "renderer: TRSYM_DIR=$src"
elif [ -f "$repo/frameworks/AppKit/symbols/trsym.c" ]; then
    src=$repo/frameworks/AppKit/symbols; echo "renderer: in tree"
else
    src=$out/u10-4; mkdir -p "$src"
    if git -C "$repo" cat-file -e "$pin^{commit}" 2>/dev/null ||
       git -C "$repo" fetch -q --depth 1 origin "$pin" 2>/dev/null; then
        for f in $files; do git -C "$repo" show "$pin:frameworks/AppKit/symbols/$f" >"$src/$f"; done
        echo "renderer: git $pin"
    else
        for f in $files; do
            curl -sSfL -o "$src/$f" "https://raw.githubusercontent.com/diggerhq/triol/$pin/frameworks/AppKit/symbols/$f"
        done
        echo "renderer: raw download $pin"
    fi
    verify_pin "$src" || { echo "U10-4-3: FAIL (pinned renderer does not match u10-4.pin)"; exit 1; }
fi
verify_pin "$src" && echo "renderer matches u10-4.pin" || echo "renderer differs from u10-4.pin (testing it anyway)"

flags="-std=c11 -O2 -Wall -Wextra -Werror -ffp-contract=off -I$src -I$here"
objs="$src/trsym.c $here/trstyle.c $here/adapter.c $here/tests/check.c"

echo "== positive"
$cc $flags $objs -lm -o "$out/check"
"$out/check" "$here/vectors.tsv"

negative() { # fault, label, expected line prefix
    echo "== negative: $2"
    $cc $flags -DTRSTYLE_FAULT_$1 $objs -lm -o "$out/neg"
    if "$out/neg" "$here/vectors.tsv" >"$out/neg.log"; then
        cat "$out/neg.log"; echo "NEGATIVE_PASSED: $1 was accepted"; exit 1
    fi
    grep -q "^$3" "$out/neg.log" || { cat "$out/neg.log"; echo "NEGATIVE_WRONG: expected $3"; exit 1; }
    grep -E '^(VECTOR_FAIL|ADAPTER_)' "$out/neg.log" | cut -c1-110
}
negative PALETTE_SWAP "palette applied in reverse layer order" "VECTOR_FAIL palette_three_colors "
negative HIER_INDEX "hierarchical ignores layer level" "VECTOR_FAIL hierarchical_three_layer "
negative STALE_POINT_SIZE "text style keeps the base point size" "VECTOR_FAIL apply_text_style_over_point_size "
echo "U10-4-3 symbol styles: PASS"
