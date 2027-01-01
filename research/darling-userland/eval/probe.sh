#!/bin/sh
# Link an original, empty executable against L04. Leave the library untouched.
set -eu
root=$(cd "$(dirname "$0")/../../.." && pwd)
out=$1
l04=$2
dyld=$3
mkdir -p "$out"
echo 'int main(void) {return 0;}' | clang --target=arm64-apple-macos14 -x c -c - -o "$out/probe.o"
ld64.lld -arch arm64 -platform_version macos 14.0 14.0 -no_uuid -no_adhoc_codesign \
  -no_function_starts -no_data_in_code_info -pagezero_size 0x4000 \
  -o "$out/probe" "$out/probe.o" -needed_library "$l04"
python3 -I "$root/runtime/start/tools/round_linkedit.py" "$out/probe"
llvm-objdump --macho --dylibs-used "$out/probe"
"${TSTART:-$root/runtime/start/target/debug/tstart}" --main /bin/probe --out "$out" \
  --image "/bin/probe=$out/probe" --image "/usr/lib/system/libsystem_kernel.dylib=$l04" \
  --interp "/usr/lib/dyld=$dyld" --slide /bin/probe=0x100000000 \
  --slide /usr/lib/system/libsystem_kernel.dylib=0x200000000 --arg probe
