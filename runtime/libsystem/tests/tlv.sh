#!/bin/sh
# A real arm64 TLS reference plus the registration entry C05 resolves by name.
set -eu
cd "$(dirname "$0")/.."
out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT
sh build-protected.sh "$out"
clang --target=arm64-apple-macos14 -ffreestanding -O2 -I ../tlv/guest -x c -c -o "$out/client.o" - <<'C'
static __thread volatile int value = 37;
#include "tlv.h"
__typeof__(&tirol_tlv_register) volatile registration = tirol_tlv_register;
int main(void) { return value; }
C
link_client() {
    ld64.lld -arch arm64 -platform_version macos 14.0 14.0 -no_adhoc_codesign \
        -no_fixup_chains -o "$out/client" "$out/client.o" "$1"
}
link_client "$out/libSystem.B.dylib"
llvm-nm -u -j "$out/client" > "$out/imports"
for symbol in __tlv_bootstrap _tirol_tlv_register; do
    grep -Fxq "$symbol" "$out/imports"
    # Keep both implementations linked, but hide one from the export trie.
    ld64.lld -arch arm64 -platform_version macos 14.0 14.0 -dylib \
        -unexported_symbol "$symbol" -o "$out/hidden.dylib" "$out/tlv.o" "$out/tlv_thunk.o"
    if link_client "$out/hidden.dylib" 2>"$out/error"; then
        echo "unexpected link without $symbol" >&2
        exit 1
    fi
    grep -Fq "undefined symbol: $symbol" "$out/error"
    echo "PASS protected provider exports $symbol and hiding it prevents linking"
done
