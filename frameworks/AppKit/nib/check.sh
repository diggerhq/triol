#!/bin/sh
set -eu
cd "$(dirname "$0")"
out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT
coding=${N05_DIR:-../../Foundation/coding}
if [ ! -f "$coding/include/tcoding.h" ]; then
    # Before N05 merges, use its pinned local Git object. No network.
    rev=2703cb638802eeaeed6fe7cdbc12ae3ed106b0a6
    git cat-file -e "$rev^{commit}" || {
        echo "Fetch worker/N05 or supply N05_DIR (see README)" >&2
        exit 1
    }
    git -C ../../.. archive "$rev" frameworks/Foundation/coding | tar -x -C "$out"
    coding=$out/frameworks/Foundation/coding
fi
python3 -I tests/vectors.py "$out"
${CC:-cc} -std=c11 -D_DEFAULT_SOURCE -Wall -Wextra -Werror -O1 -g ${CFLAGS:-} \
    -I"$coding/include" -I. nib.c "$coding"/src/*.c tests/test.c -lm -o "$out/test"
(cd "$out" && ./test)
