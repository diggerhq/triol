#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
python3 -IB - "$tmp" <<'PY'
from pathlib import Path
import runpy
import sys

out = Path(sys.argv[1])
system = runpy.run_path("../libsystem/tools/run.py")
system["link_lib"]("../libsystem/src/libsystem.S", str(out/"libSystem.B.dylib"), str(out/"system.o"))
runpy.run_path("../libsystem_kernel/tools/run.py")["build"](str(out/"kernel"), None)
runpy.run_path("../libm/tools/build.py")["build"](str(out/"math"))
PY
for image in "$tmp"/libSystem.B.dylib "$tmp"/kernel/libsystem_kernel.dylib "$tmp"/math/libsystem_m.dylib; do
    name=$(basename "$image" .dylib)
    ./generate.py "$image" "$tmp/$name.tbd"
    llvm-readtapi --compare "$name.tbd" "$image"
    cmp "$name.tbd" "$tmp/$name.tbd"
    echo "PASS $name"
done

# Exercise non-default versions, a weak definition and a re-export together.
echo '__attribute__((weak)) int optional(void) { return 42; }' |
    clang -target arm64-apple-macos14 -x c -c - -o "$tmp/api.o"
ld=(ld64.lld -arch arm64 -platform_version macos 14 14)
"${ld[@]}" -dylib -install_name /usr/lib/libExample.dylib -current_version 7.2.1 \
    -compatibility_version 3.1 -reexport_library "$tmp/libSystem.B.dylib" "$tmp/api.o" -o "$tmp/api.dylib"
./generate.py "$tmp/api.dylib" "$tmp/api.tbd"
for field in 'current-version: +7.2.1' 'compatibility-version: +3.1' 'weak-symbols: .*_optional' \
             'libraries: .*/usr/lib/libSystem.B.dylib' 'install-name: .*/usr/lib/libExample.dylib'; do
    grep -E "$field" "$tmp/api.tbd"
done

# ___error occurs in both C04 and the L15 import list. No fallback search.
printf '.text\n.globl _main\n_main: b ___error\n' |
    clang -target arm64-apple-macos14 -x assembler -c - -o "$tmp/main.o"
link() {
    "${ld[@]}" -Z -L"$1" "$tmp/main.o" -lSystem -lc++ -lobjc -o "$tmp/main"
}
link "$PWD"
mkdir "$tmp/bad"
cp -L ./*.tbd "$tmp/bad/"
sed -i 's/___error, //' "$tmp/bad/libSystem.tbd"
if llvm-readtapi --compare "$tmp/bad/libSystem.tbd" "$tmp/libSystem.B.dylib" >"$tmp/diff" 2>&1; then
    exit 1
fi
grep '___error' "$tmp/diff"
if link "$tmp/bad" >"$tmp/link" 2>&1; then exit 1; fi
grep 'undefined symbol: ___error' "$tmp/link"
echo "PASS missing export rejected by compare and ld64.lld"

# Exercise the L04 MIG name containing a YAML escape through the real linker.
printf '.text\n.globl _main\n_main: b _task_register_dyld_shared_cache%s\n' '_image_info' |
    clang -target arm64-apple-macos14 -x assembler -c - -o "$tmp/mig.o"
"${ld[@]}" -Z -L"$PWD" "$tmp/mig.o" -lsystem_kernel -o "$tmp/mig"
echo "PASS L04 MIG reference"

# Refuse other targets without clobbering a previously published interface.
echo 'int other(void) { return 0; }' |
    clang -target x86_64-apple-macos14 -x c -c - -o "$tmp/other.o"
ld64.lld -arch x86_64 -platform_version macos 14 14 -dylib -install_name /usr/lib/libOther.dylib \
    "$tmp/other.o" -o "$tmp/other.dylib"
if ./generate.py "$tmp/other.dylib" "$tmp/libSystem.B.tbd" >"$tmp/reject" 2>&1; then exit 1; fi
grep 'expected only arm64-macos' "$tmp/reject"
cmp libSystem.B.tbd "$tmp/libSystem.B.tbd"
echo "PASS wrong target rejected without overwriting output"
