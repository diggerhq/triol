#!/bin/sh
set -eu
cd "$(dirname "$0")"
export TZ=UTC0
python3 -IB prepare.py "$1" "$2"
clang -std=gnu11 -O2 -fblocks -pthread -isystem "$SWIFT" -I"$2" -Wall -Werror     -Wno-unused-variable host.c -L"$SWIFT/linux" -Wl,-rpath,"$SWIFT/linux"     -lFoundation ${CFLAGS:-} -o "$2/host"
"$2/host"
