#!/usr/bin/env bash
# STUB (F10 not on main yet): materialize F10's drivers/network at a pinned commit of
# worker/F10 (PR #168) into kernel/net/build/f10/network, where Cargo.toml points.
# When F10 merges, the path becomes ../../drivers/network and this script goes away.
set -euo pipefail
F10_COMMIT=376e9659d9e75452d83b16dfb826a5223d055856
cd "$(dirname "$0")/.."
DEST=build/f10/network
if [ -f "$DEST/.f10-commit" ] && [ "$(cat "$DEST/.f10-commit")" = "$F10_COMMIT" ]; then
    exit 0
fi
if ! git cat-file -e "$F10_COMMIT^{commit}" 2>/dev/null; then
    git fetch -q --depth=1 origin "$F10_COMMIT"
fi
rm -rf build/f10 && mkdir -p build/f10/tmp
git -C "$(git rev-parse --show-toplevel)" archive "$F10_COMMIT" drivers/network | tar -x -C build/f10/tmp
mv build/f10/tmp/drivers/network "$DEST" && rm -rf build/f10/tmp "$DEST/evidence"
echo "$F10_COMMIT" > "$DEST/.f10-commit"
echo "F10 at $F10_COMMIT -> kernel/net/$DEST"
