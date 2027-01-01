#!/bin/sh
# Exercise the pinned handler without changing either dependency.
set -eu
cd "$(dirname "$0")/../../.."
pin=08a1ebdbf782ab86fac9b15c986a03d49ba81bcd
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
git archive "$pin" kernel/abort-payload >"$work/payload.tar"
tar xf "$work/payload.tar" -C "$work"
tar --exclude=target -cf "$work/local.tar" kernel/bsd kernel/memory kernel/traps
tar xf "$work/local.tar" -C "$work"
cd "$work/kernel/bsd/abort"
cargo generate-lockfile --offline
cargo fmt --check
cargo clippy --locked --offline --all-targets -- -D warnings
cargo build --locked --offline --target aarch64-unknown-none-softfloat
cargo test --locked --offline

reject() {
    cp "$1" "$work/original"
    sed -i "$2" "$1"
    if cargo test --locked --offline --test signal dyld_stub_terminates_with_sigabrt -- --exact >"$work/log" 2>&1 ||
        ! grep -F 'test dyld_stub_terminates_with_sigabrt ... FAILED' "$work/log"; then
        cat "$work/log"
        exit 1
    fi
    echo "REJECTED $3"
    cp "$work/original" "$1"
}
reject ../src/calls.rs 's/520 | 521/520/' unsupported-521
reject src/lib.rs 's/^ *signal,$/signal: 0,/' zero-signal
../../abort-payload/check.sh
