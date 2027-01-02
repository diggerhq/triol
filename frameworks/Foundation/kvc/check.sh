#!/bin/sh
# N06 check: KVC, KVO, NSPredicate/NSExpression, NSAttributedString (stub runtime)
# and NSLocale/NSCalendar/NSNumberFormatter/NSDateFormatter (ICU), on the host.
# Each run must match its pinned transcript in vectors/; each negative-control
# mutant must make its test fail. Needs clang and ICU (pkg-config icu-i18n).
set -eu
here=$(cd "$(dirname "$0")" && pwd)
cd "$here"
out=${TMPDIR:-/tmp}/n06-check.$$
mkdir -p "$out"
trap 'rm -rf "$out"' EXIT
CC=${CC:-clang}
CFLAGS="-std=c11 -D_GNU_SOURCE -g -O1 -Wall -Wextra -Werror -fsanitize=address,undefined -fno-sanitize-recover=undefined -Iinclude -Itests"
CORE="src/util.c src/kvc.c src/kvo.c src/predicate.c src/attrstr.c tests/stub_rt.c tests/test_core.c -Wl,--wrap=malloc -Wl,--wrap=free"
FMT="src/util.c src/fmt_icu.c tests/stub_rt.c tests/test_fmt.c"
ICU=$(pkg-config --cflags --libs icu-i18n icu-uc) || { echo "BLOCKED: ICU not found (pkg-config icu-i18n)"; exit 2; }
ICULIB=$(pkg-config --variable=libdir icu-uc)
ICUVER=$(pkg-config --modversion icu-uc)
# stub runtime objects live for the whole process by design; leaks are checked
# by the tests' own allocation counters instead
export ASAN_OPTIONS=detect_leaks=0 UBSAN_OPTIONS=halt_on_error=1
run() { LD_LIBRARY_PATH="$ICULIB${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}" "$@"; }
status=0

echo "cc: $($CC --version | head -1); icu: $ICUVER"
# shellcheck disable=SC2086
$CC $CFLAGS $CORE -o "$out/core"
# shellcheck disable=SC2086
$CC $CFLAGS $FMT $ICU -o "$out/fmt"
for t in core fmt; do
    if run "$out/$t" >"$out/$t.txt" 2>&1 && cmp -s "$out/$t.txt" "vectors/$t-transcript.txt"; then
        echo "PASS $t ($(tail -1 "$out/$t.txt"))"
    else
        echo "FAIL $t"; diff -u "vectors/$t-transcript.txt" "$out/$t.txt" | head -40 || true; status=1
    fi
done

# negative controls: each mutant must be caught by the test it targets
for m in core:DOUBLE_NOTIFY core:UNSHARED_DEPS core:NO_COALESCE fmt:UNIX_EPOCH; do
    t=${m%%:*}; name=${m#*:}
    if [ "$t" = core ]; then src=$CORE; lib=; else src=$FMT; lib=$ICU; fi
    # shellcheck disable=SC2086
    $CC $CFLAGS -DTK_MUTANT_$name $src $lib -o "$out/mutant"
    if run "$out/mutant" >"$out/mutant.txt" 2>&1; then
        echo "FAIL mutant $name survived"; status=1
    else
        echo "PASS mutant $name caught ($(grep -c '^FAIL' "$out/mutant.txt") failing checks)"
    fi
done

# the core must also build for the Mac target the reference tool uses (no SDK:
# freestanding-compatible compile only, not a link)
if $CC --target=arm64-apple-macos13 -std=c11 -Wall -Wextra -Werror -Wno-unused-command-line-argument -Iinclude -fsyntax-only \
        src/util.c src/kvc.c src/kvo.c src/predicate.c src/attrstr.c 2>"$out/mac.txt"; then
    echo "PASS arm64-apple-macos13 syntax"
else
    echo "FAIL arm64-apple-macos13 syntax"; cat "$out/mac.txt"; status=1
fi
exit $status
