#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")"
export PATH=/usr/lib/llvm-19/bin:$PATH
if [[ $# == 0 ]]; then
    root=$(mktemp -d)
    trap 'rm -rf "$root"' EXIT
    ./prepare.sh "$root"
    ./build.sh "$root"
    # Keep #270's configuration and Ninja command, only compile the needed object.
    tools="$root/runtime/swift/tools"
    sed '/^ninja -C build-core/,$d' "$tools/build.sh" > "$tools/configure.sh"
    bash "$tools/configure.sh"
    ninja -C "$root/runtime/swift/work/build-core" stubs/CMakeFiles/swiftStdlibStubs.dir/Stubs.cpp.o
else
    root=$1
fi
python3 -B check.py "$root" "${2:-$root/runtime/swift}"
