#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")"
b=$PWD/build
target=aarch64-unknown-none-softfloat
cargo build --manifest-path ../stack-protector/Cargo.toml --locked --offline --release \
    --target "$target" --example seed --features guest
cargo build --locked --offline --manifest-path ../start/Cargo.toml --bin tstart
sh build.sh "$b"
sh ../start/guest/build.sh "$b"
sh ../start/harness/build.sh "$b"
clang --target=aarch64-none-elf -ffreestanding -mgeneral-regs-only -ffixed-x18 -O1 \
    -I ../../kernel/fpsimd/include -c ../stdio/tests/entry.c -o "$b/entry.o"
ld.lld --gc-sections --wrap=c05_enter_el0 -T ../start/harness/link.ld -o "$b/test.elf" \
    "$b"/{boot,entry,enter_el0,fpsimd}.o ../stack-protector/target/$target/release/examples/libseed.a
cc=(clang --target=arm64-apple-macos14 -O1 -ffreestanding)
ld=(ld64.lld -arch arm64 -platform_version macos 14.0 14.0 -no_uuid -no_adhoc_codesign \
    -no_function_starts -no_data_in_code_info)
lib=$b/libSystem.B.dylib
fix=$b/libc05fix.dylib
"${cc[@]}" -fno-stack-protector -c ../stdio/tests/early.c -o "$b/early.o"
"${ld[@]}" -no_fixup_chains -dylib -install_name /usr/lib/libc05fix.dylib -o "$fix" "$b/early.o" "$lib"
python3 -I caller.py > "$b/caller.c"
"${cc[@]}" -fstack-protector-all -c "$b/caller.c" -o "$b/caller.o"
"${ld[@]}" -fixup_chains -pagezero_size 0x4000 -o "$b/caller" "$b/caller.o" "$lib" "$fix"
# Test-only providers. Trap on any call, or flip quotient bit 127.
sed "s/^    ret$/    eor x1, x1, #0x8000000000000000\\n    ret/" udivti3.S > "$b/flip.S"
sed "/^___udivti3:$/a\    brk #1" udivti3.S > "$b/trap.S"
for variant in flip trap; do
    clang --target=arm64-apple-macos14 -c "$b/$variant.S" -o "$b/$variant.o"
    "${ld[@]}" -dylib -compatibility_version 1.0.0 -current_version 1.0.0 \
        -install_name /usr/lib/libSystem.B.dylib -o "$b/$variant.dylib" \
        "$b"/{libsystem,protector,stdio,abort,file,strings}.o "$b/$variant.o"
done
python3 -I ../start/tools/round_linkedit.py "$b"/{without,flip,trap}.dylib "$lib" "$fix" "$b/caller"
python3 -I check.py
