#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")"
export PATH=/usr/lib/llvm-19/bin:$PATH
root=$(mktemp -d)
trap 'rm -rf "$root"' EXIT
extract() {
    if ! git cat-file -e "$1^{commit}" 2>/dev/null; then
        git fetch --no-tags --depth=1 origin "$1"
    fi
    git archive "$@" | tar -xC "$root"
}
cd ../..
extract cbbd705c1c1de0d122fa76866308e657beb07f6d runtime/{libsystem,stack-protector,stdio,udivti3,abort,file-io,c-strings}
extract d95817484cbd31a173a1638c31a165763827cbab research/libsystem-owners
extract 11a55a129bcd8b9455b5c0d964cffeb07ff916d7 runtime/tbd
extract e177edcbeb387736c23e2e528371b22534d227c7 runtime/libplatform
extract af357169d3d8585817ec390da8c3783804ee28ca runtime/libpthread
extract 20f4d7eaf8ef2b593d9cc6af6fe43fffb41209b3 runtime/swift
cd research/libsystem-adoption
swift=$root/runtime/swift
if (( $# )); then
    # Reuse only the Ninja build. Replay inputs still come from the pin.
    ln -s "$(realpath "$1")/work" "$swift/work"
else
    sed '/^ninja -C build-core/,$d' "$swift/tools/build.sh" > "$swift/tools/configure.sh"
    bash "$swift/tools/configure.sh"
    ninja -C "$swift/work/build-core" stubs/CMakeFiles/swiftStdlibStubs.dir/Stubs.cpp.o
fi
python3 -IB replay.py "$root"
