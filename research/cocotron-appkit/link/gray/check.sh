#!/bin/sh
set -eu
cd "$(dirname "$0")"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
"${HOST_CC:-cc}" -std=c11 -Wall -Wextra -Werror -Itests gray.c tests/record.c -o "$tmp/record"
"$tmp/record"
echo "PASS gray and alpha, named space, ownership and both creation failures"
if [ "${1:-}" = --arm64 ]; then
    clang -target aarch64-linux-gnu -ffreestanding -fno-stack-protector -O2 \
        -nostdlib -static -fuse-ld=lld -Itests gray.c tests/record.c tests/start.s -o "$tmp/arm"
    qemu-aarch64 "$tmp/arm"
    echo "PASS ARM64 Linux user-mode recording provider"
fi
