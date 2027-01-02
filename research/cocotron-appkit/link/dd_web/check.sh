#!/bin/sh
# SPDX-License-Identifier: Apache-2.0
set -eu
cd "$(dirname "$0")"
: "${SWIFT:?set SWIFT to the Linux lib/swift directory}"
out=$(mktemp -d)
trap 'rm -f "$out/probe"; rmdir "$out"' EXIT
clang -fblocks -isystem "$SWIFT" -Wall -Wextra -Werror -O2 ${CFLAGS:-} \
    detector.c test.c -L"$SWIFT/linux" -Wl,-rpath,"$SWIFT/linux" -lFoundation -o "$out/probe"
"$out/probe"
