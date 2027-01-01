#!/bin/sh
set -eu
cd "$(dirname "$0")/../.."
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
for mode in ordered early status; do
    flags=
    if [ "$mode" = early ]; then flags=-DEARLY; fi
    if [ "$mode" = status ]; then flags=-DBAD_EXIT; fi
    clang --target=aarch64-none-elf -ffreestanding -O2 -mgeneral-regs-only $flags \
        -c integration/rung8/tests/transport.c -o "$tmp/$mode.o"
    ld.lld -Ttext=0x40200000 -e _start "$tmp/$mode.o" -o "$tmp/$mode.elf"
done
python3 -B -E -m integration.rung8.tests.controls "$tmp" "$@"
