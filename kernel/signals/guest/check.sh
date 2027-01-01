#!/bin/sh
set -eu
cd "$(dirname "$0")"
root=$(cd ../../.. && pwd)
out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT
export CARGO_TARGET_DIR="$out/target"
pin=be27ce09e8ce8ffd712ef4a7ed5cfb44de232450
if [ -f ../qemu/src/guest.rs ]; then
    pin=HEAD
fi
git -C "$root" cat-file -e "$pin^{commit}" 2>/dev/null ||
    git -C "$root" fetch --no-tags --depth=1 origin "$pin"
echo "K03 $(git -C "$root" rev-parse "$pin")"
git -C "$root" archive "$pin" kernel/signals > "$out/signals.tar"
tar -xf "$out/signals.tar" -C "$out"
for crate in boot machvm memory mmu traps mach; do
    ln -s "$root/kernel/$crate" "$out/kernel/$crate"
done
sh build.sh "$out" "$root/runtime/start"
target=aarch64-unknown-none-softfloat
q="$out/kernel/signals/qemu"
cp "$q/src/guest.rs" "$out/original"
for mode in normal mutant; do
    cp "$out/original" "$q/src/guest.rs"
    python3 -I adapter.py "$out" "--$mode"
    cargo build --offline --locked --manifest-path "$q/Cargo.toml" --target "$target"
    elf="$CARGO_TARGET_DIR/$target/debug/tirol-signals-qemu"
    sha256sum "$out/probe" "$elf"
    python3 -I verify.py "$mode" "$elf"
done
