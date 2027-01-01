#!/bin/sh
set -eu
cd "$(dirname "$0")"
out=$1
target=aarch64-unknown-none-softfloat
for mode in window blank; do
    set --
    if [ "$mode" = blank ]; then set -- --features blank; fi
    rustup run 1.90.0 cargo rustc --locked --target "$target" --release --target-dir "$out" "$@" -- \
        -C link-arg=-T"$PWD/../../../drivers/virtio-gpu/link.ld"
    cp "$out/$target/release/text-fixture" "$out/$mode.elf"
done
