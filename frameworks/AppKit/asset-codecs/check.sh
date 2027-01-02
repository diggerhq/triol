#!/bin/sh
# U12-1 host check. Usage: frameworks/AppKit/asset-codecs/check.sh (from anywhere).
# Needs a C compiler, Python 3 and the upstream lzfse library as a test-time
# encoder (Debian: liblzfse-dev; or LZFSE_PREFIX=<dir with include/ and lib/>).
# Extra compiler flags through CFLAGS, e.g. the ASan/UBSan run in README.md.
set -eu
cd "$(dirname "$0")"
out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT
cc=${CC:-cc}
flags="-std=c11 -D_DEFAULT_SOURCE -Wall -Wextra -Werror -O2 -g ${CFLAGS:-}"

python3 -I tests/mkvectors.py "$out/vx"
cmp tests/vectors.json "$out/vx/vectors.json" || {
    echo "tests/vectors.json is stale: python3 tests/mkvectors.py DIR and copy DIR/vectors.json" >&2
    exit 1
}
sha256sum tests/vectors.json
(cd "$out/vx/zip" && cat *.in | sha256sum | sed 's/-$/zip corpus inputs/')

# Pixels and zip.
$cc $flags -I. lzfse.c inflate.c pixels.c tests/test.c -o "$out/test"
"$out/test" "$out/vx"

# Negative control: swapped channel order must fail every pixel format.
$cc $flags -DTC_MUTANT_SWAP -I. lzfse.c inflate.c pixels.c tests/test.c -o "$out/mutant"
if TC_PIXELS_ONLY=1 "$out/mutant" "$out/vx" >"$out/mutant.log"; then
    echo "FAIL swapped-channel mutant passed the pixel vectors" >&2
    exit 1
fi
sed 's/^/mutant_swap /' "$out/mutant.log"
if grep -q 'mismatches=0$' "$out/mutant.log"; then
    echo "FAIL swapped-channel mutant passed a pixel format" >&2
    exit 1
fi

# LZFSE and LZVN against the upstream encoder.
inc= lib=
if [ -n "${LZFSE_PREFIX:-}" ]; then
    inc="-I$LZFSE_PREFIX/include"
    lib="-L$LZFSE_PREFIX/lib -Wl,-rpath,$LZFSE_PREFIX/lib"
elif [ ! -f /usr/include/lzfse.h ]; then
    echo "Upstream lzfse encoder not found: apt-get install liblzfse-dev, or set LZFSE_PREFIX" >&2
    exit 1
fi
# shellcheck disable=SC2086
$cc $flags -I. $inc lzfse.c tests/roundtrip.c $lib -llzfse -o "$out/roundtrip"
"$out/roundtrip"
"$out/roundtrip" --named
"$out/roundtrip" --negative
echo "U12-1 PASS"
