#!/bin/sh
# L05-2 Mac capture (for the coordinator; needs an arm64 Mac with Xcode or CLT).
# Run from a copy of runtime/libc-abi:  sh tools/mac-capture.sh OUT_DIR
# Compiles the same probe against the Mac's SDK, runs it, grades both records,
# and checks libSystem exports when dyld_info is available. Writes no SDK
# content, only the probe's numbers, link names, tool versions and hashes.
set -eu
cd "$(dirname "$0")/.."
out=${1:?usage: mac-capture.sh OUT_DIR}
mkdir -p "$out"
cc=${CC:-cc}
{
    sw_vers; uname -a; sysctl -n machdep.cpu.brand_string hw.optional.arm64 sysctl.proc_translated 2>/dev/null || true
    "$cc" --version; xcrun --show-sdk-path; xcrun --show-sdk-version
    shasum -a 256 probe/probe.c vectors/layout.json tools/*.py
} > "$out/env.txt" 2>&1
status=0
"$cc" -arch arm64 -S -emit-llvm -O0 -o "$out/mac.ll" probe/probe.c
python3 -I tools/extract.py ir "$out/mac.ll" --label mac-sdk-ir > "$out/mac-ir.json"
python3 -I tools/check.py "$out/mac-ir.json" > "$out/check-ir.txt" || status=1
"$cc" -arch arm64 -O0 -DTIROL_PROBE_RUN -o "$out/probe-run" probe/probe.c
"$out/probe-run" > "$out/mac-run.txt"
python3 -I tools/extract.py run "$out/mac-run.txt" --label mac-sdk-run > "$out/mac-run.json"
python3 -I tools/check.py "$out/mac-run.json" > "$out/check-run.txt" || status=1
# Is struct stat64 declared on arm64? (expected: no)
if "$cc" -arch arm64 -S -emit-llvm -O0 -DTIROL_PROBE_STAT64 -o "$out/stat64.ll" probe/probe.c 2> "$out/stat64.err"; then
    echo "stat64 declared" > "$out/stat64.txt"
    python3 -I tools/extract.py ir "$out/stat64.ll" --label mac-stat64 > "$out/mac-stat64.json"
    python3 -I tools/check.py "$out/mac-stat64.json" >> "$out/stat64.txt" || status=1
else
    echo "stat64 not declared" > "$out/stat64.txt"
fi
# Observation only: link names under strict POSIX instead of _DARWIN_C_SOURCE.
"$cc" -arch arm64 -S -emit-llvm -O0 -D_POSIX_C_SOURCE=200809L -DTIROL_PROBE_SYMBOLS_ONLY \
    -o "$out/posix.ll" probe/probe.c 2> "$out/posix.err" &&
    grep '^@"tirol_sym' "$out/posix.ll" > "$out/posix-symbols.txt" || echo "posix mode did not compile" > "$out/posix-symbols.txt"
# Exports of the real libc pieces (shared-cache dylibs; dyld_info on macOS 13+).
if command -v dyld_info > /dev/null 2>&1; then
    for lib in /usr/lib/system/libsystem_c.dylib /usr/lib/system/libsystem_kernel.dylib; do
        dyld_info -exports "$lib" 2>/dev/null | awk '{print $NF}'
    done | sort -u > "$out/exports.txt"
    python3 -I tools/check.py "$out/mac-ir.json" --exports "$out/exports.txt" > "$out/check-exports.txt" || status=1
fi
( cd "$out" && shasum -a 256 *.json *.txt > SHA256SUMS )
cat "$out"/check-*.txt "$out/stat64.txt"
exit $status
