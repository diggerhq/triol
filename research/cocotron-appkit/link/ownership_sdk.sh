#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# Run from the repository root. Keep the four timing variants intact.
set -euo pipefail
export LC_ALL=C
out=${1:?fresh absolute directory}
[[ $out == /* ]]
timing=45040089efe762f41f542960ebecb73e3511814e
owner=fe3f3748a11626ccb31a5bbc39399d17de40b3fc
link=research/cocotron-appkit/link
lib=runtime/libsystem_kernel
mkdir "$out"
git archive "$timing" "$link" | tar -xC "$out"
(
    export GIT_DIR=$(git rev-parse --absolute-git-dir)
    cd "$out"
    bash "$link/l04.sh" "$out/base"
)
# Regenerate from the ownership facts with the same public-wrapper generator.
mkdir "$out/owner"
cp -R "$out/base/runtime" "$out/base/spec" "$out/owner/"
git show "$owner:$lib/facts/xnu-l04.json" > "$out/owner/$lib/facts/xnu-l04.json"
cd "$out/owner"
python3 -IB "$lib/tools/gen.py" gen
for unit in bsd.S mach.S mig_unsupported.S; do cmp "gen/$unit" "../base/obj/gen/$unit"; done
echo '76e3ed9d1611cb132a563756357f46cd166d832966824e714f5ae770f2dfb73b  gen/mig.c' | sha256sum -c -
cat gen/mig.c ../base/spawn_dir.h > mig-dir.c
clang --target=arm64-apple-macos14 -O2 -ffreestanding -fno-builtin -nostdlib \
    -fno-stack-protector -ffixed-x18 -fno-exceptions -fno-unwind-tables \
    -fno-asynchronous-unwind-tables -I"$lib/src" -c mig-dir.c -o mig-dir.o
cd ../base/obj
{ cat exports-reply; echo _mach_memory_entry_ownership; } | sort > "$out/exports"
ld64.lld -arch arm64 -platform_version macos 14 14 -dylib \
    -install_name /usr/lib/system/libsystem_kernel.dylib -compatibility_version 1 \
    -current_version 1 -fixup_chains -no_uuid -adhoc_codesign -undefined error \
    -exported_symbols_list "$out/exports" -o "$out/libsystem_kernel.dylib" \
    bsd-timed.o closure.o compat-sleep.o errno.S.o getcpu.o mach.S.o mach_msg.c.o \
    "$out/owner/mig-dir.o" mig_unsupported.S.o strings.o proc.c.o pgroup.o reply.o nanosleep.o
cd "$out"
llvm-nm -gjU libsystem_kernel.dylib | sort | diff -u exports -
echo '754e1ec59b43bf69cdaf062989cfd53f5ab5e1b76acda87642792046f857f7e2  libsystem_kernel.dylib' | sha256sum -c -
