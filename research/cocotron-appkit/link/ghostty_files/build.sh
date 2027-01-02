#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
set -euo pipefail
export LC_ALL=C
here=$(realpath "$(dirname "$0")")
base=$(realpath "${1:?ownership_sdk.sh output}")
out=${2:?new absolute output directory}
if [[ $# != 2 && ! ( $# == 3 && $3 == --with-guards ) ]]; then
    echo "usage: build.sh OUT806 NEW_ABSOLUTE_OUTPUT [--with-guards]" >&2
    exit 2
fi
[[ $out == /* ]]
(cd "$base" && echo '754e1ec59b43bf69cdaf062989cfd53f5ab5e1b76acda87642792046f857f7e2  libsystem_kernel.dylib' | sha256sum -c -)
mkdir "$out"
src="$base/owner/runtime/libsystem_kernel/src"
cc -O2 -I"$src" -include "$base/base/spawn_fixture.c" \
    "$here/spawn_test.c" -o "$out/spawn-test"
"$out/spawn-test"
cat "$base/owner/mig-dir.c" "$here/fchdir.h" "$here/files.h" > "$out/files.c"
clang --target=arm64-apple-macos14 -O2 -ffreestanding -fno-builtin -nostdlib \
    -fno-stack-protector -ffixed-x18 -fno-exceptions -fno-unwind-tables \
    -fno-asynchronous-unwind-tables -I"$src" -c "$out/files.c" -o "$out/files.o"
extra=()
exports=(_renameat _renameatx_np _futimens _posix_spawn_file_actions_addfchdir_np)
if [[ ${3:-} == --with-guards ]]; then
    rev=5a6c650bac5c2100a0deb4bc6b7f5607545420b0
    git show "$rev:research/cocotron-appkit/link/port_guard.c" > "$out/port_guard.c"
    clang --target=arm64-apple-macos14 -O2 -ffreestanding -fno-stack-protector -ffixed-x18 \
        -c "$out/port_guard.c" -o "$out/port_guard.o"
    extra+=("$out/port_guard.o")
    # mach_port_unguard already belongs to the pinned #806 image.
    exports+=(_mach_port_guard _mach_voucher_deallocate)
fi
{ llvm-nm -gjU "$base/libsystem_kernel.dylib"
  printf '%s\n' "${exports[@]}"
} | sort > "$out/exports"
cd "$base/base/obj"
ld64.lld -arch arm64 -platform_version macos 14 14 -dylib \
    -install_name /usr/lib/system/libsystem_kernel.dylib -compatibility_version 1 \
    -current_version 1 -fixup_chains -no_uuid -adhoc_codesign -undefined error \
    -exported_symbols_list "$out/exports" -o "$out/libsystem_kernel.dylib" \
    bsd-timed.o closure.o compat-sleep.o errno.S.o getcpu.o mach.S.o mach_msg.c.o \
    "$out/files.o" mig_unsupported.S.o strings.o proc.c.o pgroup.o reply.o nanosleep.o "${extra[@]}"
cd "$out"
llvm-nm -gjU libsystem_kernel.dylib | sort | diff -u exports -
sha256sum libsystem_kernel.dylib
