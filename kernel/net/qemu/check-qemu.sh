#!/bin/sh
# K06 guest run: build the harness twice and boot each under QEMU (isolated hubport
# segment, see run.py). The normal build must pass every case; the negative-control build
# (`neg-swap-sigpipe`: SIGPIPE and EPIPE swapped) must fail exactly `sigpipe` and
# `nosigpipe`. Logs and ELF hashes go to kernel/net/evidence/.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
ev="$here/../evidence"
mkdir -p "$ev"
t=aarch64-unknown-none-softfloat
# Reproducible ELFs: the checkout path (in panic locations and debug names) becomes /triol.
root=$(cd "$here/../../.." && pwd)
export RUSTFLAGS="--remap-path-prefix=$root=/triol"
cd "$here"
cargo build --locked --release --target $t
cargo build --locked --release --target $t --features neg-swap-sigpipe --target-dir target/neg
elf=target/$t/release/tirol-net-qemu
neg=target/neg/$t/release/tirol-net-qemu
sha256sum "$elf" "$neg" | sed "s#  .*/neg/.*#  tirol-net-qemu (neg-swap-sigpipe)#; s#  target/.*#  tirol-net-qemu#" > "$ev/elf.sha256"
python3 -I run.py "$elf" --log "$ev/qemu.log"
python3 -I run.py "$neg" --log "$ev/qemu-neg-swap-sigpipe.log" --expect-fail sigpipe,nosigpipe
echo "K06 QEMU: PASS (normal passes; swapped SIGPIPE/EPIPE fails sigpipe and nosigpipe)"
