#!/bin/sh
# U10-3 dynamic colors and drawing appearance scope: host build and tests.
# Needs clang, GCC libobjc4 and libBlocksRuntime (standing in for L09).
# Builds against the pinned U10 stub (stub/) and, when U10's module is
# present at ../appearance (or U10_DIR), against the real U10 too.
# OBJC_LIBS / BLOCKS_LIBS override link lines; ARTIFACTS=<dir> keeps logs.
set -eu
cd "$(dirname "$0")"
out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT
objc=${OBJC_LIBS:--l:libobjc.so.4}
blocks=${BLOCKS_LIBS:--lBlocksRuntime}
u10=${U10_DIR:-../appearance}
modes=stub
if [ -f "$u10/Appearance.m" ]; then modes="stub u10"; fi

build() { # mode output extra-flags...
    mode=$1 exe=$2
    shift 2
    case $mode in
    stub) inc="-Istub" src="stub/Appearance.m stub/root.m" ;;
    u10)
        inc="-I$u10/tests -I$u10 -DU103_WITH_U10"
        src="$u10/Appearance.m $u10/Image.m $u10/Png.m $u10/tests/root.m $u10/tests/View.m"
        ;;
    esac
    # shellcheck disable=SC2086
    clang -fblocks -fexceptions -fobjc-exceptions -Wall -Wextra -Werror -I. $inc "$@" \
        DynamicColor.m $src tests/units.m $objc $blocks -lm -o "$out/$exe"
}
vec() { python3 -I -c "import json,sys;d=json.load(open('vectors.json'));$1" ; }

for mode in $modes; do
    echo "== mode $mode"
    # Positive: every named check passes.
    build "$mode" units
    "$out/units" >"$out/$mode.log" || { cat "$out/$mode.log"; exit 1; }
    cat "$out/$mode.log"
    build "$mode" hook -DU103_TEST_OVERRIDE_HOOK
    "$out/hook" >"$out/$mode-hook.log" || { cat "$out/$mode-hook.log"; exit 1; }
    tail -2 "$out/$mode-hook.log"
    for c in $(vec "print(*d['checks'])"); do
        grep -qx "ok $c" "$out/$mode.log" || { echo "FAIL: check $c missing ($mode)" >&2; exit 1; }
    done
    grep -qx "ok OVERRIDE_RESTORE" "$out/$mode-hook.log"

    # Traps: unsupported paths print T0 UNSUPPORTED and exit 77.
    vec "[print(t['case'],t['what']) for t in d['traps']]" | while read -r case what; do
        rc=0
        "$out/units" "$case" 2>"$out/err" || rc=$?
        if [ "$rc" != 77 ] || ! grep -Fxq "T0 UNSUPPORTED 0 $what" "$out/err"; then
            echo "FAIL trap $case: rc=$rc" >&2; cat "$out/err" >&2; exit 1
        fi
        echo "trap $case -> $what"
    done

    # Negative controls: each mutant build fails its named check.
    vec "[print(m['define'],m['fails']) for m in d['mutants']]" | while read -r def fails; do
        build "$mode" mutant "-D$def"
        if "$out/mutant" >"$out/$mode-$def.log"; then
            echo "FAIL: mutant $def passed" >&2; exit 1
        fi
        grep -q "^FAIL $fails:" "$out/$mode-$def.log" || {
            echo "FAIL: mutant $def did not fail $fails" >&2; cat "$out/$mode-$def.log" >&2; exit 1
        }
        echo "negative $def -> FAIL $fails"
    done
done

if [ -n "${ARTIFACTS:-}" ]; then mkdir -p "$ARTIFACTS" && cp "$out"/*.log "$ARTIFACTS"/; fi
echo "U10-3 dynamic-color: PASS ($modes; host, guest run pending)"
