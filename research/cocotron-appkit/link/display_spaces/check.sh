#!/bin/sh
set -eu
cd "$(dirname "$0")"
: "${SWIFT:?path to the Swift lib/swift directory}"
out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT
clang -std=gnu11 -O2 -fblocks -Wall -Wextra -Werror -isystem "$SWIFT" \
  host.c spaces.c uuid.c -L"$SWIFT/linux" -Wl,-rpath,"$SWIFT/linux" \
  -lFoundation ${CFLAGS:-} -o "$out/check"
"$out/check"
sh ../gray/check.sh
