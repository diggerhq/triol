#!/bin/sh
set -eu
cd "$(dirname "$0")"
root=$(cd ../../.. && pwd)
s=$root/runtime/start
b=$(mktemp -d)
trap 'rm -rf "$b"' EXIT
export CARGO_TARGET_DIR=$b/target
cargo build -q --manifest-path "$s/Cargo.toml" --locked --offline --bin tstart
for step in fixtures guest harness; do sh "$s/$step/build.sh" "$b"; done
for name in raw job; do
    clang --target=arm64-apple-macos14 -O1 -ffreestanding -fno-builtin -fno-stack-protector \
        -Wall -Wextra -Werror -Wno-unused-command-line-argument -c "$name.c" -o "$b/$name.o"
    clang --target=arm64-apple-macos14 -c bsd.S -o "$b/bsd.o"
    ld64.lld -arch arm64 -platform_version macos 14.0 14.0 -no_uuid -no_adhoc_codesign \
        -no_function_starts -no_data_in_code_info -pagezero_size 0x4000 \
        -o "$b/$name" "$b/$name.o" "$b/bsd.o" "$b/libSystem.B.dylib"
    python3 -I "$s/tools/round_linkedit.py" "$b/$name"
    "$b/target/debug/tstart" --main "/bin/$name" --out "$b/$name.launch" \
        --image "/bin/$name=$b/$name" --slide "/bin/$name=0x100000000" \
        --image "/usr/lib/libSystem.B.dylib=$b/libSystem.B.dylib" \
        --slide /usr/lib/libSystem.B.dylib=0x200000000 --interp "/usr/lib/dyld=$b/dyld" \
        --interp-slide 0x300000000 --store-va 0x500000000 --handoff-va 0x580000000 \
        --stack-top 0x600000000 --arg "/bin/$name" > "$b/$name.json" || { cat "$b/$name.json"; exit 1; }
done

# Keep the upstream boot, page tables, validation, trap and exit diagnostics.
sed '/^static void serve/i #include "bridge.h"
    /carry clear: success/a\    if (nr != 1) { dispatch(f); return; }
' "$s/harness/kernel.c" > "$b/kernel.c"
sed 's/\. += 0x10000;/\. += 0x800000;/' "$s/harness/link.ld" > "$b/link.ld"
clang --target=aarch64-none-elf -ffreestanding -fno-builtin -nostdlib -mgeneral-regs-only \
    -mstrict-align -ffixed-x18 -fno-pic -O1 -I. -I../../fpsimd/include -c "$b/kernel.c" -o "$b/kernel.o"
target=aarch64-unknown-none-softfloat
lib=$CARGO_TARGET_DIR/$target/release
link() {
    ld.lld -T "$b/link.ld" -o "$b/$1.elf" "$b/boot.o" "$b/kernel.o" "$b/enter_el0.o" \
        "$b/fpsimd.o" "$2"
}
cargo build -q -p tirol-vfs --offline --locked --release --target "$target"


# Compile from relative paths so the temporary directory is absent from
# panic locations. Reuse the same VFS dependency as the positive kernel.
cp -R ../src "$b/tty"
cp console.rs "$b/"
build_tty() (
    export RUSTUP_TOOLCHAIN=$(rustup show active-toolchain | cut -d' ' -f1)
    cd "$b"
    compile() {
        rustc --edition=2021 --target "$target" -O -C panic=abort -L "dependency=$lib/deps" "$@"
    }
    set -- "$lib"/deps/libtirol_vfs-*.rlib
    compile --crate-type rlib --crate-name tirol_tty tty/lib.rs --extern tirol_vfs="$1"
    compile --crate-type staticlib --crate-name k14_guest console.rs --extern tirol_tty=libtirol_tty.rlib
)
build_tty
link good "$b/libk14_guest.a"
dev=$b/tty/dev.rs
sed -i '/fn input(/,/^    }/s/if let Some(pg) = t.pgrp {/if let Some(pg) = t.session { \/\/ mutant/' "$dev"
test "$(grep -c '// mutant' "$dev")" = 1
build_tty
link mutant "$b/libk14_guest.a"
if [ "${STOCK:-0}" = 1 ]; then
    cp "$b/kernel.elf" "$b/good.elf"
fi
python3 -I serial.py "$b"
