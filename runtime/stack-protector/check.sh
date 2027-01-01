#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")"
mkdir -p build
b=$PWD/build
cargo test --locked --offline
target=aarch64-unknown-none-softfloat
cargo build --locked --offline --release --target "$target" --example seed --features guest
cargo build --locked --offline --manifest-path ../start/Cargo.toml --bin tstart
sh ../start/guest/build.sh "$b"
sh ../start/harness/build.sh "$b"
clang --target=aarch64-none-elf -ffreestanding -mgeneral-regs-only -ffixed-x18 -O1 \
    -I ../../kernel/fpsimd/include -c tests/entry.c -o "$b/entry.o"
ld.lld --gc-sections --wrap=c05_enter_el0 -T ../start/harness/link.ld -o "$b/test.elf" \
    "$b"/{boot,entry,enter_el0,fpsimd}.o target/$target/release/examples/libseed.a
cc=(clang --target=arm64-apple-macos14)
ld=(ld64.lld -arch arm64 -platform_version macos 14.0 14.0 -no_uuid -no_adhoc_codesign \
    -no_function_starts -no_data_in_code_info)
"${cc[@]}" -c ../libsystem/src/libsystem.S -o "$b/base.o"
"${cc[@]}" -c protector.S -o "$b/protector.o"
lib=$b/libSystem.B.dylib
"${ld[@]}" -dylib -install_name /usr/lib/libSystem.B.dylib -compatibility_version 1.0.0 \
    -current_version 1.0.0 -o "$lib" "$b/base.o" "$b/protector.o"
fix=$b/libc05fix.dylib
"${cc[@]}" -O1 -fno-stack-protector -ffreestanding -c tests/early.c -o "$b/early.o"
"${ld[@]}" -no_fixup_chains -dylib -install_name /usr/lib/libc05fix.dylib -o "$fix" "$b/early.o" "$lib"
"${cc[@]}" -c tests/damage.S -o "$b/damage.o"
"${cc[@]}" -O1 -ffreestanding -fstack-protector-all -fno-omit-frame-pointer -S tests/probe.c -o "$b/probe.s"
sed '/^_protected_call:/,/^[[:space:]]*ret/s/^[[:space:]]*b\.ne[[:space:]].*/ nop/' "$b/probe.s" > "$b/bypass.s"
for p in probe bypass; do
    "${cc[@]}" -c "$b/$p.s" -o "$b/$p.o"
    "${ld[@]}" -fixup_chains -pagezero_size 0x4000 -o "$b/$p" "$b/$p.o" "$b/damage.o" "$lib" "$fix"
done
python3 -I ../start/tools/round_linkedit.py "$lib" "$fix" "$b/probe" "$b/bypass"
python3 -I tests/check.py
