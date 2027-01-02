#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# Run with a completed link/l04.sh output and a fresh absolute directory.
set -euo pipefail
export LC_ALL=C
out=${2:?fresh absolute directory}
[[ "$out" == /* ]]
mkdir "$out"
cd "$1/obj"
echo 'fec2d7872c47947949425e99e35ad0abc90376805788f8354747f2826d2468a7  reply.dylib' | sha256sum -c -
# Only the public C API takes a packed mach_timespec_t. Leave the raw trap alone.
python3 -IB - "$out" <<'PY'
import sys
from pathlib import Path
src = Path("gen/bsd.S").read_text()
old = "_semaphore_timedwait:\nmovn x16, #37\nsvc #0x80\nret\n"
if src.count(old) != 1:
    raise ValueError("unexpected public veneer")
new = "_semaphore_timedwait:\nlsr x2, x1, #32\nmov w1, w1\nb _semaphore_timedwait_trap\n"
(Path(sys.argv[1]) / "timed.S").write_text(src.replace(old, new))
PY
clang --target=arm64-apple-macos14 -c "$out/timed.S" -o "$out/timed.o"
ld64.lld -arch arm64 -platform_version macos 14 14 -dylib \
  -install_name /usr/lib/system/libsystem_kernel.dylib -compatibility_version 1 -current_version 1 \
  -fixup_chains -no_uuid -adhoc_codesign -exported_symbols_list exports-reply \
  -o "$out/timed.dylib" "$out/timed.o" closure.o compat.o errno.S.o getcpu.o mach.S.o \
  mach_msg.c.o mig-dir.o mig_unsupported.S.o strings.o proc.c.o pgroup.o reply.o
llvm-nm -gjU "$out/timed.dylib" | sort | diff -u exports-reply -
sha256sum "$out/timed.dylib"
