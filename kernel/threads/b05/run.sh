#!/bin/sh
# F03 joined to B05 (kernel/tasks): fmt, clippy, the glue tests, the glue
# mutants, and the blocked thread-stack interface check. Host only.
set -eu
cd "$(dirname "$0")"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-target}"
cargo fmt -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
python3 -I mutants.py
# The missing interface must still be missing; when B05 adds it, this says so.
trap 'rm -f tests/second_stack.rs' EXIT
cp blocked/second_stack.rs tests/
if cargo test --quiet --test second_stack >/dev/null 2>"$CARGO_TARGET_DIR/blocked.err"; then
    echo "thread stacks in a task: interface now present; retire blocked/second_stack.rs"
    exit 1
fi
grep -E "^error\[E0599\]: no method named \`(space_mut|unmap)\`" "$CARGO_TARGET_DIR/blocked.err" | sort -u
echo "thread stacks in a task: BLOCKED (no Task::space_mut, no Backend unmap)"
echo "F03 with B05: pass"
