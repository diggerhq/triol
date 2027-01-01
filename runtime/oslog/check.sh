#!/bin/sh
set -eu
cd "$(dirname "$0")"
out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT
flags="-Wall -Wextra -Werror -O2"
clang $flags -c test.c -o "$out/test.o"
for src in decode runtime; do
 clang $flags -ffreestanding -c "$src.c" -o "$out/$src.o"
 clang $flags --target=arm64-apple-macos14 -ffreestanding -fno-stack-protector -c "$src.c" -o "$out/$src.arm.o"
done
clang $flags -Dmain=run_probe -c probe.c -o "$out/probe.o"
clang $flags --target=arm64-apple-macos14 -ffreestanding -fno-stack-protector -c probe.c -o "$out/client.o"
cc "$out/probe.o" "$out/test.o" "$out/runtime.o" "$out/decode.o" -o "$out/test"
"$out/test" 2>"$out/stderr" || { cat "$out/stderr"; exit 1; }
diff -u expected.txt "$out/stderr"
python3 -IB - "$out" <<'PY'
import sys
sys.path.insert(0, '../libsystem_kernel/tools')
import run
run.build(sys.argv[1], None)
PY
ld64.lld -arch arm64 -platform_version macos 14 14 -dylib -install_name /usr/lib/system/libsystem_trace.dylib "$out"/*.arm.o "$out/libsystem_kernel.dylib" -o "$out/trace.dylib"
llvm-objdump -d "$out/trace.dylib" | grep -Eq "brk[[:space:]]+#(0x4c05|19461)"
test "$(llvm-nm -u "$out/trace.dylib")" = _write
ld64.lld -arch arm64 -platform_version macos 14 14 "$out/client.o" "$out/trace.dylib" -o "$out/client"
echo "PASS host controls, stderr vector and arm64 Mach-O link"
