#!/bin/sh
# Coordinator only. Use a fresh PTY on native arm64 macOS.
set -eu
cd "$(dirname "$0")"
test "$(uname -sm)" = "Darwin arm64"
test "$(sysctl -in sysctl.proc_translated)" != 1
b=$(mktemp -d)
trap 'rm -rf "$b"' EXIT
sw_vers
uname -smr
cc --version
for name in raw job; do
    cc -arch arm64 -std=c11 -D_DARWIN_C_SOURCE -DREFERENCE -O1 -Wall -Wextra -Werror \
       -o "$b/$name" "$name.c"
done
python3 -I serial.py "$b" --mac
