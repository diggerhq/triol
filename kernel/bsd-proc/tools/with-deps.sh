#!/bin/sh
# Builds a temporary kernel/ tree: this checkout's kernel/ plus F06's kernel/process and
# K11's kernel/spawn at the pinned commits (both unmerged), then runs check.sh there on
# this working copy of kernel/bsd-proc. Remove once F06 and K11 are on main.
# Usage: tools/with-deps.sh [check.sh args...]
set -eu
F06=46905664448dd1e979299d8c86b4828e08fdb34e   # worker/F06, PR #166
K11=b3682d644f779e6bca9c3893c839aace2f03e84b   # worker/K11, PR #323
here="$(cd "$(dirname "$0")/.." && pwd)"
top="$(git -C "$here" rev-parse --show-toplevel)"
for c in "$F06" "$K11"; do
  git -C "$top" cat-file -e "$c^{commit}" 2>/dev/null || git -C "$top" fetch -q origin "$c" ||
    git -C "$top" fetch -q origin worker/F06 worker/K11
done
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
(cd "$top" && tar -c --exclude='*/target' kernel qa/runner) | tar -x -C "$tmp"
rm -rf "$tmp/kernel/process" "$tmp/kernel/spawn" "$tmp/kernel/bsd-proc"
git -C "$top" archive "$F06" kernel/process | tar -x -C "$tmp"
git -C "$top" archive "$K11" kernel/spawn | tar -x -C "$tmp"
mkdir "$tmp/kernel/bsd-proc"
(cd "$here" && tar -c --exclude=./target --exclude=./qemu/target .) | tar -x -C "$tmp/kernel/bsd-proc"
echo "deps: F06 $F06 K11 $K11"
CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$here/target}" QEMU_TARGET_DIR="${QEMU_TARGET_DIR:-$here/qemu/target}" \
  EVIDENCE_DIR="${EVIDENCE_DIR:-$here/evidence}" "$tmp/kernel/bsd-proc/check.sh" "$@"
