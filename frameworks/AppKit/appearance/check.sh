#!/bin/sh
# U10 appearance and images: host build and tests (GNUstep libobjc stub root).
# Set OBJC_LIBS to override the link line; set ARTIFACTS=<dir> to keep scenes.
set -eu
cd "$(dirname "$0")"
out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT
libs=${OBJC_LIBS:--l:libobjc.so.4}
src="Appearance.m Image.m Png.m tests/root.m tests/View.m"
build() {
    # shellcheck disable=SC2086
    clang -Wall -Wextra -Werror -Itests -I. $src "tests/$1.m" $libs -lm -o "$out/$1"
}
build units
build scene
python3 -I tests/mkpng.py "$out/res"

# Positive: unit tests.
"$out/units" "$out/res"

# Unimplemented entry points trap as T0 UNSUPPORTED.
expect_trap() {
    rc=0
    "$out/units" "$out/res" "$1" 2>"$out/err" || rc=$?
    if [ "$rc" != 77 ] || ! grep -Fxq "T0 UNSUPPORTED 0 $2" "$out/err"; then
        echo "FAIL trap $1: rc=$rc" >&2; cat "$out/err" >&2; exit 1
    fi
    echo "trap $1 -> $2"
}
expect_trap interlaced png_interlaced
expect_trap deep png_depth16
expect_trap tiff image_decode_tiff
expect_trap system named_system_image
expect_trap components nscolor_components_of_dynamic
expect_trap nocontext draw_without_context
: >"$out/res/Assets.car"
expect_trap car asset_catalog_car

# Positive: both appearances graded by role.
for a in aqua darkAqua; do
    "$out/scene" "$a" "$out/$a.ppm" "$out/$a.json"
done
python3 -I grade.py roles.json "$out/aqua.json" "$out/darkAqua.json" | tee "$out/grade.json"

# Negative control 1: a template drawn without tinting must be caught.
"$out/scene" darkAqua "$out/raw.ppm" "$out/raw.json" --untinted
if python3 -I grade.py roles.json "$out/aqua.json" "$out/raw.json" >"$out/neg1.json"; then
    echo "FAIL: untinted template passed the grader" >&2; exit 1
fi
grep -q '"code": "TEMPLATE_UNTINTED"' "$out/neg1.json"
echo "negative untinted template -> TEMPLATE_UNTINTED"

# Negative control 2: an app that ignores the appearance must be caught.
cp "$out/aqua.ppm" "$out/same.ppm"
sed 's/"appearance":"aqua"/"appearance":"darkAqua"/' "$out/aqua.json" >"$out/same.json"
if python3 -I grade.py roles.json "$out/aqua.json" "$out/same.json" >"$out/neg2.json"; then
    echo "FAIL: appearance-blind rendering passed the grader" >&2; exit 1
fi
grep -q '"code": "APPEARANCE_IGNORED"' "$out/neg2.json"
echo "negative appearance ignored -> APPEARANCE_IGNORED"

if [ -n "${ARTIFACTS:-}" ]; then
    mkdir -p "$ARTIFACTS"
    cp "$out"/aqua.* "$out"/darkAqua.* "$out"/raw.* "$out"/grade.json "$out"/neg1.json "$out"/neg2.json "$ARTIFACTS"/
fi
echo "U10 appearance: PASS (host, stub root; guest run pending)"
