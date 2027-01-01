#!/bin/sh
# K06 checks. Usage: kernel/net/check.sh [--qemu]   (from anywhere)
# Host: F10 fetch (pinned, see tools/fetch-f10.sh), fmt, clippy (host and guest), host
# tests, guest build of the layer and of the QEMU harness, mutants (negative coverage).
# --qemu: qemu/check-qemu.sh, the guest run and its SIGPIPE/EPIPE-swapped negative control.
# Needs rustup 1.90.0 with aarch64-unknown-none-softfloat, clippy, rustfmt, git, python3 and,
# for --qemu, qemu-system-aarch64 10 listing virt-8.2.
set -eu
cd "$(dirname "$0")"
t=aarch64-unknown-none-softfloat
tools/fetch-tcp.sh
(cd adapter && cargo fmt -- --check && cargo clippy --locked --all-targets -- -D warnings && cargo test --locked)
cargo test --offline --manifest-path build/tcp/Cargo.toml
cargo fmt -- --check
(cd qemu && cargo fmt -- --check)
cargo clippy --locked --all-targets -- -D warnings
cargo clippy --locked --target $t -- -D warnings
(cd qemu && cargo clippy --locked --release --target $t -- -D warnings)
cargo test --locked
cargo build --locked --release --target $t
(cd qemu && cargo build --locked --release --target $t)
python3 -I mutants.py
if [ "${1:-}" = "--qemu" ]; then
    qemu/check-qemu.sh
    (cd qemu && python3 -I tcp.py)
fi
echo "K06 check: pass"
