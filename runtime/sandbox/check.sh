#!/bin/sh
set -eu
cd "$(dirname "$0")"
ulimit -c 0
out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT
flags="-std=c11 -Wall -Wextra -Werror -O2"
cc $flags sandbox.c test.c -o "$out/test"
printf '(version 1)(deny default)\000(allow default)' > "$out/nul"
printf '(version 1)(deny default)%4096s' '' > "$out/large"
"$out/test" "$out/nul" "$out/large"

# Link-only inventory of the six runtime dependencies. No host SDK or execution.
cat > "$out/libSystem.tbd" <<'TBD'
--- !tapi-tbd
tbd-version: 4
targets: [ arm64-macos ]
install-name: /usr/lib/libSystem.B.dylib
exports:
  - targets: [ arm64-macos ]
    symbols: [ ___error, _malloc, _free, _open, _close, _read ]
...
TBD
for src in client sandbox; do
    clang --target=arm64-apple-macos14 $flags -Wno-unused-command-line-argument \
        -ffreestanding -fno-stack-protector -c "$src.c" -o "$out/$src.o"
done
link() {
    ld64.lld -arch arm64 -platform_version macos 14 14 "$@"
}
link -dylib -install_name /usr/lib/libsandbox.1.dylib -current_version 1.0 \
    "$out/sandbox.o" "$out/libSystem.tbd" -o "$out/libsandbox.1.dylib"
link "$out/client.o" "$out/libsandbox.1.dylib" -o "$out/client"
llvm-nm -uj "$out/client" | LC_ALL=C sort > "$out/imports"
diff -u imports.txt "$out/imports"
llvm-objdump -d "$out/libsandbox.1.dylib" | grep -Eq 'brk[[:space:]]+#(0x4c05|19461)'
echo "PASS seven arm64 Mach-O imports and unsupported trap"
