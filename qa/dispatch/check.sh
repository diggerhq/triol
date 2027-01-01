#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
set -euo pipefail
cd "$(dirname "$0")/../.."
pin=198ffbc1de5a6904f4cc9e3dfd6e46e185133ed9
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
if ! git cat-file -e "$pin^{commit}" 2>/dev/null; then
    git fetch --no-tags --depth=1 origin "$pin"
fi
git archive "$pin" runtime/dispatch | tar -xC "$tmp"
src=$tmp/runtime/dispatch/src
# Keep R02's mutex implementation, excluding only the AArch64 syscall boundary.
{ echo '#include "internal.h"'; sed -n '/^void r02_lock(/,$p' "$src/sys.c"; } > "$tmp/locks.c"
lib=$(dirname "$(command -v clang)")/../lib
build() {
    clang -std=gnu11 -fblocks -pthread -O2 -I"$src" -I"$src/../include" \
        qa/dispatch/{linux,suite}.c "$tmp/locks.c" "$src"/{object,sync}.c "$1" \
        -L"$lib" -Wl,-rpath,"$lib" -lBlocksRuntime -o "$2"
}
build "$src/queue.c" "$tmp/real"
sed '/if (excl && q->running) break;/d' "$src/queue.c" > "$tmp/mutant.c"
build "$tmp/mutant.c" "$tmp/mutant"
python3 qa/dispatch/run.py "$tmp" "$@"
