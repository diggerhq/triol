#!/bin/sh
# Pre-integration of F03 with B05 (kernel/tasks), which is not on main yet.
# Builds a temporary tree: this checkout's kernel/{boot,traps,image,memory,mmu,threads}
# plus kernel/tasks from B05 commit REF (default: the pinned one below), then
# runs fmt, clippy, the glue tests and the glue mutants in kernel/threads/b05.
#   run.sh [REF]
# Prints "B05 pre-integration: NOT RUN" and exits 3 when REF is unavailable.
set -eu
PIN=f425c834a611f82e5b1ffe597404e3a9d540e2b7 # worker/B05, PR #33
REF=${1:-$PIN}
here=$(cd "$(dirname "$0")" && pwd)
root=$(git -C "$here" rev-parse --show-toplevel)
git -C "$root" cat-file -e "$REF^{commit}" 2>/dev/null ||
    git -C "$root" fetch -q origin worker/B05 2>/dev/null || true
if ! git -C "$root" cat-file -e "$REF:kernel/tasks/Cargo.toml" 2>/dev/null; then
    echo "B05 pre-integration: NOT RUN ($REF unavailable)"
    exit 3
fi
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
mkdir -p "$tmp/kernel"
for c in boot traps image memory mmu threads; do
    (cd "$root/kernel" && tar cf - --exclude=target "$c") | tar xf - -C "$tmp/kernel"
done
git -C "$root" archive "$REF" kernel/tasks | tar xf - -C "$tmp"
echo "B05 pre-integration against $(git -C "$root" rev-parse "$REF")"
cd "$tmp/kernel/threads/b05"
export CARGO_TARGET_DIR="$tmp/target"
cargo fmt -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
python3 -I mutants.py
# The missing interface must still be missing; when B05 adds it, this says so.
cp blocked/second_stack.rs tests/
if cargo test --quiet --test second_stack >/dev/null 2>"$tmp/blocked.err"; then
    echo "thread stacks in a task: interface now present; retire blocked/second_stack.rs"
    exit 1
fi
grep -E "^error\[E0599\]: no method named \`(space_mut|unmap)\`" "$tmp/blocked.err" | sort -u
echo "thread stacks in a task: BLOCKED (no Task::space_mut, no Backend unmap)"
rm tests/second_stack.rs
echo "B05 pre-integration: pass"
