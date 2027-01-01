#!/bin/sh
# U12 host check. Usage: frameworks/AppKit/assets/check.sh (from anywhere).
# Builds fixtures with tests/mkcar.py in a temp dir, checks the committed
# machine-readable vectors are current, builds and runs tests/test.c.
set -eu
cd "$(dirname "$0")"
out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT
coding=${N05_DIR:-../../Foundation/coding}
if [ ! -f "$coding/include/tcoding.h" ]; then
    # Before N05 merges, use its pinned Git object. No network.
    rev=2703cb638802eeaeed6fe7cdbc12ae3ed106b0a6
    git cat-file -e "$rev^{commit}" 2>/dev/null || {
        echo "Fetch worker/N05 (git fetch origin worker/N05) or set N05_DIR" >&2
        exit 1
    }
    git -C ../../.. archive "$rev" frameworks/Foundation/coding | tar -x -C "$out"
    coding=$out/frameworks/Foundation/coding
fi
python3 -I tests/mkcar.py "$out/fx"
cmp tests/vectors.json "$out/fx/vectors.json" || {
    echo "tests/vectors.json is stale: python3 tests/mkcar.py DIR and copy DIR/vectors.json" >&2
    exit 1
}
(cd "$out/fx" && sha256sum Assets.car *.strings *.stringsdict vectors.json)
${CC:-cc} -std=c11 -D_DEFAULT_SOURCE -Wall -Wextra -Werror -O1 -g ${CFLAGS:-} \
    -I"$coding/include" -I. -Itests assets.c strings.c "$coding"/src/*.c tests/test.c -lm \
    -o "$out/test"
"$out/test" "$out/fx"
