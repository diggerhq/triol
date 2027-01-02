#!/bin/sh
# L11 check: host tests, probe vector, arm64 Mach-O build, link and traps.
set -eu
cd "$(dirname "$0")"
out=${L11_OUT:-$(mktemp -d)}
[ -n "${L11_OUT:-}" ] || trap 'rm -rf "$out"' EXIT
flags="-std=gnu17 -Wall -Wextra -Werror -O2"
src="src/common.c src/directory.c src/resolver.c src/notify.c src/unsupported.c"

# Host: the library with host file shims and a fake notifyd.
cc $flags -fno-builtin -Dmain=run_probe -c probe.c -o "$out/probe.o"
cc $flags -fno-builtin $src tests/test.c tests/host_shim.c tests/fake_notifyd.c \
  "$out/probe.o" -o "$out/test"
"$out/test"
"$out/test" probe >"$out/probe.txt"
diff -u expected.txt "$out/probe.txt"
# The same tests under ASan and UBSan.
san="-std=gnu17 -g -fno-builtin -fsanitize=address,undefined -fno-sanitize-recover=all"
cc $san -Dmain=run_probe -c probe.c -o "$out/probe.san.o"
cc $san $src tests/test.c tests/host_shim.c tests/fake_notifyd.c "$out/probe.san.o" -o "$out/test.san"
"$out/test.san" 2>/dev/null
"$out/test.san" probe | diff -u expected.txt -

# arm64: libsystem_info against L04 and a liblaunch stand-in.
arm="--target=arm64-apple-macos14 -ffreestanding -fno-stack-protector -fno-builtin"
mkdir -p "$out/lib"
for f in $src; do
  clang $flags $arm -c "$f" -o "$out/lib/$(basename "$f" .c).o"
done
python3 -IB - "$out" <<'PY'
import sys
sys.path.insert(0, '../libsystem_kernel/tools')
import run
run.build(sys.argv[1] + '/l04', None)
PY
l04="$out/l04/libsystem_kernel.dylib"
clang $flags $arm -c tests/launch_stub.c -o "$out/launch_stub.o"
ld64.lld -arch arm64 -platform_version macos 14 14 -dylib \
  -install_name /usr/lib/system/libxpc.dylib "$out/launch_stub.o" -o "$out/libxpc.dylib"
ld64.lld -arch arm64 -platform_version macos 14 14 -dylib \
  -install_name /usr/lib/system/libsystem_info.dylib \
  "$out"/lib/*.o "$l04" "$out/libxpc.dylib" -o "$out/libsystem_info.dylib"
llvm-nm -u "$out/libsystem_info.dylib" >"$out/imports.txt"
diff -u imports.txt "$out/imports.txt"
llvm-nm -gU "$out/libsystem_info.dylib" | awk '{print $3}' | sort >"$out/exports.txt"
diff -u exports.txt "$out/exports.txt"
python3 -IB tests/traps.py "$out/libsystem_info.dylib"
clang $flags $arm -c probe.c -o "$out/probe.arm.o"
ld64.lld -arch arm64 -platform_version macos 14 14 "$out/probe.arm.o" \
  "$out/libsystem_info.dylib" "$l04" -o "$out/l11-probe"
llvm-objdump --macho --dylibs-used "$out/l11-probe" | grep -q libsystem_info
python3 -IB mutants.py | tail -1
echo "PASS host tests, probe vector, mutants, arm64 libsystem_info link, imports, exports and traps"
