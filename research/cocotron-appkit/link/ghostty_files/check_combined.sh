#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# From the #854 repository root. Test both clients with one kernel source tree.
set -euo pipefail
export LC_ALL=C
base=$(realpath "${1:?ownership_sdk.sh output}")
work=${2:?new absolute output directory}
[[ $work == /* ]]
mkdir "$work"
rev=5a6c650bac5c2100a0deb4bc6b7f5607545420b0
link=research/cocotron-appkit/link
files=$link/ghostty_files
mkdir "$work/tree"
git archive HEAD kernel runtime drivers desktop spec rust-toolchain.toml "$files" | tar -xC "$work/tree"
git archive "$rev" kernel/mach/src/{abi,ipc}.rs runtime/start/harness/{kernel.c,runloop.rs,port_guard} \
    "$link"/{guard_sdk.sh,port_guard.c} | tar -xC "$work/tree"

bash "$files/build.sh" "$base" "$work/files"
bash "$work/tree/$link/guard_sdk.sh" "$base" "$work/guards"
bash "$files/build.sh" "$base" "$work/combined" --with-guards
echo "3b447f0d3673257e00cb75cc2ce3c0e84f95e937b79909ffcd57c2f5442f7888  $work/files/libsystem_kernel.dylib" | sha256sum -c -
sort -u "$work/files/exports" "$work/guards/exports" | diff -u - "$work/combined/exports"
test "$(wc -l < "$work/combined/exports")" = 969
cd "$work/tree"
python3 -IB "$files/check.py" "$base" "$work/combined" "$work/file-run"
python3 -IB runtime/start/harness/port_guard/check.py "$base" "$work/combined" "$work/guard-run"
cmp "$work/file-run/kernel.elf" "$work/guard-run/kernel.elf"
