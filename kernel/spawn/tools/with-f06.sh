#!/bin/sh
# Runs check.sh on a temporary tree: kernel/ of F06's branch plus this kernel/spawn, so
# the F06 adapter runs against the real process table before F06 merges.
# Usage: tools/with-f06.sh [ref]   (default origin/worker/F06)
set -eu
ref="${1:-origin/worker/F06}"
here="$(cd "$(dirname "$0")/.." && pwd)"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
git -C "$here" fetch -q origin "${ref#origin/}" 2>/dev/null || true
echo "F06 base: $(git -C "$here" rev-parse "$ref")"
git -C "$(git -C "$here" rev-parse --show-toplevel)" archive "$ref" kernel | tar -x -C "$tmp"
rm -rf "$tmp/kernel/spawn"
mkdir "$tmp/kernel/spawn"
(cd "$here" && tar -c --exclude=./target --exclude=./f06/target .) | tar -x -C "$tmp/kernel/spawn"
CARGO_TARGET_DIR="$here/target/with-f06" "$tmp/kernel/spawn/check.sh"
