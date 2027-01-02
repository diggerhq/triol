#!/bin/sh
set -eu
cd "$(dirname "$0")"
out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT
ulimit -c 0
include=${DISPATCH_INCLUDE:-../dispatch/include}
if [ ! -f "$include/dispatch/dispatch.h" ]; then
    test -z "${DISPATCH_INCLUDE:-}" || exit 1
    include=tests/include
fi
echo "dispatch headers: $include"
compile() {
    clang -std=c11 -Wall -Wextra -Werror -Wno-unused-command-line-argument -O2 -I"$include" "$@"
}
compile executor.c tests/test.c -pthread -o "$out/test"
compile -target arm64-apple-macos13 -ffreestanding -c executor.c -o "$out/executor.o"
python3 -I tests/check.py "$out"
