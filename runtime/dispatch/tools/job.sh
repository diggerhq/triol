#!/usr/bin/env bash
# After tools/run.py. Link the unmodified L16-1 probe without a TBD.
set -euo pipefail
cd "$(dirname "$0")/.."
d=build/run
pin=39a9b3a4f61f652d35494528bb9a422cb975517c
git show "$pin:runtime/swift-concurrency/tests/job.c" > "$d/job.c"
echo "40c0acdce4b83922ec8da08df964b4bc8636d7ab9254738dcef3a61fe11bcf6d  $d/job.c" | sha256sum -c -
clang -target arm64-apple-macos27 -ffreestanding -Iinclude -c "$d/job.c" -o "$d/job.o"
link=(ld64.lld -arch arm64 -platform_version macos 27 27 -dylib "$d/job.o")
"${link[@]}" "$d/libdispatch.dylib" -o "$d/job.dylib"
llvm-nm -uj "$d/job.dylib" | grep -Fx _dispatch_async_swift_job
llvm-nm -gjU "$d/libdispatch.dylib" > "$d/exports"
grep -vxF _dispatch_async_swift_job "$d/exports" > "$d/without-job"
ld64.lld -arch arm64 -platform_version macos 14 14 -dylib -undefined dynamic_lookup \
  -exported_symbols_list "$d/without-job" "$d"/macho-*.o -o "$d/negative.dylib"
diff -u "$d/without-job" <(llvm-nm -gjU "$d/negative.dylib")
if "${link[@]}" "$d/negative.dylib" -o "$d/bad.dylib" > "$d/negative.log" 2>&1; then
  echo "FAIL link succeeded without Swift job SPI"
  exit 1
fi
grep -F 'undefined symbol: _dispatch_async_swift_job' "$d/negative.log"
echo 'PASS L16-1 job link and missing-export control'
