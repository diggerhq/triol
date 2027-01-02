#!/usr/bin/env bash
# Separate Darwin concurrency build using an existing L15 cache and a real guest library tree.
set -euo pipefail
if (( $# != 3 )); then echo "usage: $0 L15_WORK GUEST_ROOT NEW_OUT" >&2; exit 2; fi
here=$(cd "$(dirname "$0")/.." && pwd)
cache=$(cd "$1" && pwd -P)
lib=$(cd "$2/usr/lib" && pwd -P)
tc=$cache/tc/usr
export LD_LIBRARY_PATH=$cache/hostlibs${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}
pin=$(awk '$1=="swift" {print $5}' "$here/pins.tsv")
[[ $(git -C "$cache/swift" rev-parse HEAD) == "$pin" ]] || { echo "Swift pin mismatch" >&2; exit 1; }
for f in libSystem.B libc++.1 libc++abi libobjc.A system/libdispatch; do
  [[ -f $lib/$f.dylib ]] || { echo "missing guest $f.dylib" >&2; exit 1; }
done
mkdir "$3"
cd "$3"
out=$PWD
sdk=$out/sysroot
mkdir -p sysroot/usr/lib/system res logs
ln -s "$cache/sysroot/"{SDKSettings.json,System} sysroot/
ln -s "$cache/sysroot/usr/include" sysroot/usr/
# Do not inherit the L15 link-only declarations or Linux dispatch.
for f in "$lib"/system/*.dylib; do ln -s "$f" sysroot/usr/lib/system/; done
for f in libSystem.B libc++.1 libc++abi libobjc.A; do ln -s "$lib/$f.dylib" sysroot/usr/lib/; done
ln -s libSystem.B.dylib sysroot/usr/lib/libSystem.dylib
ln -s libc++.1.dylib sysroot/usr/lib/libc++.dylib
ln -s libobjc.A.dylib sysroot/usr/lib/libobjc.dylib
cmake -G Ninja -S "$cache/swift/Runtimes/Core" -B build \
  -DCMAKE_TOOLCHAIN_FILE="$here/cmake/tirol-darwin-arm64.cmake" -DTIROL_SWIFT_TOOLCHAIN="$tc" \
  -DTIROL_VERSION_OBJECT="$cache/os_version_check.o" -DTIROL_SYSROOT="$sdk" -DTIROL_LD64="$(command -v ld64.lld)" \
  -DCMAKE_OSX_DEPLOYMENT_TARGET=27.0 -DSwiftCore_TARGET_VARIANT_DEPLOYMENT_TARGET=27.0 \
  -C "$cache/swift/Runtimes/Core/cmake/caches/Vendors/Apple/arm64-MacOSX.cmake" \
  -DSwiftCore_ENABLE_BACKTRACING=OFF -DSwiftCore_ENABLE_STDLIB_TRACING=OFF \
  -DSwiftCore_OPTIMIZATION_REMARKS=OFF -DSwiftCore_ENABLE_RUNTIME_FUNCTION_COUNTERS=OFF \
  -DCMAKE_POLICY_DEFAULT_CMP0195=NEW -DCMAKE_INSTALL_NAME_DIR=/usr/lib/swift \
  -DCMAKE_BUILD_WITH_INSTALL_NAME_DIR=ON -DCMAKE_INSTALL_PREFIX="$out/install" \
  -DSwiftCore_ENABLE_CONCURRENCY=ON -DSwiftCore_CONCURRENCY_GLOBAL_EXECUTOR=dispatch \
  -Ddispatch_IMPLIB="$sdk/usr/lib/system/libdispatch.dylib" -Ddispatch_INCLUDE_DIR="$sdk/usr/include" \
  >logs/configure.log 2>&1
cmake --build build --target install --parallel "${JOBS:-6}" >logs/build.log 2>&1
ln -s ../install/lib/swift res/macosx
ln -s macosx/shims res/shims
ln -s "$("$tc/bin/clang" -print-resource-dir)" res/clang
