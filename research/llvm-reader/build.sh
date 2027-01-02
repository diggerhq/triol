#!/usr/bin/env bash
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
B=$(cd "$1" && pwd)
SRC=${SRC:-$B/src}
CC=${CC:-$(command -v clang)}
CXX=${CXX:-$(command -v clang++)}
for tool in "$CC" "$CXX" llvm-tblgen ld64.lld; do
    version=$("$tool" --version)
    [[ "$version" == *21.1.8* ]] || { echo "require $tool 21.1.8" >&2; exit 2; }
done
resource=${RESOURCE_DIR:-$("$CC" -print-resource-dir)}
target=arm64-apple-macos14
jobs=${JOBS:-3}
[[ "$jobs" =~ ^[1-4]$ ]] || exit 2
if [[ ! -d "$B/sysroot" ]]; then
    [[ ! -e "$B/sysroot.work" ]] || exit 2
    bash "$here/../../runtime/swift/tools/mksysroot.sh" "$B/oss" "$B/sysroot"
fi
inc=$B/sysroot/usr/include
cp "$B/oss/Libinfo/lookup.subproj/pwd.h" "$B/oss/copyfile/copyfile.h" "$inc/"
cp -R "$B/oss/xnu/bsd/bsm" "$inc/"
base=(-G Ninja -DCMAKE_SYSTEM_NAME=Darwin -DCMAKE_SYSTEM_PROCESSOR=arm64
    -DCMAKE_OSX_ARCHITECTURES=arm64 -DCMAKE_OSX_DEPLOYMENT_TARGET=14.0
    -DCMAKE_OSX_SYSROOT="$B/sysroot" -DCMAKE_TRY_COMPILE_TARGET_TYPE=STATIC_LIBRARY
    -DCMAKE_AR="$(command -v llvm-ar)" -DCMAKE_RANLIB="$(command -v llvm-ranlib)"
    -DCMAKE_C_COMPILER="$CC" -DCMAKE_CXX_COMPILER="$CXX"
    -DCMAKE_C_COMPILER_TARGET="$target" -DCMAKE_CXX_COMPILER_TARGET="$target"
    -DCMAKE_C_FLAGS="-resource-dir=$resource" -DCMAKE_CXX_FLAGS="-resource-dir=$resource")
cmake -S "$SRC/runtimes" -B "$B/hdr" -C "$SRC/libcxx/cmake/caches/Apple.cmake" "${base[@]}" \
    -DLLVM_ENABLE_RUNTIMES="libcxx;libcxxabi" -DCMAKE_INSTALL_PREFIX="$B/sysroot/usr" \
    -DLIBCXX_INCLUDE_TESTS=OFF -DLIBCXX_INCLUDE_BENCHMARKS=OFF >"$B/hdr.log" 2>&1
ninja -C "$B/hdr" -j"$jobs" install-cxx-headers install-cxxabi-headers >>"$B/hdr.log" 2>&1
cmake -S "$SRC/llvm" -B "$B/build" "${base[@]}" -DCMAKE_BUILD_TYPE=MinSizeRel \
    -DLLVM_TABLEGEN="$(command -v llvm-tblgen)" -DLLVM_DEFAULT_TARGET_TRIPLE="$target" \
    -DLLVM_HOST_TRIPLE="$target" -DLLVM_TARGETS_TO_BUILD='' -DLLVM_ENABLE_ASSERTIONS=OFF \
    -DLLVM_INCLUDE_TESTS=OFF -DLLVM_INCLUDE_BENCHMARKS=OFF -DLLVM_INCLUDE_EXAMPLES=OFF \
    -DLLVM_BUILD_TOOLS=OFF -DLLVM_ENABLE_ZLIB=OFF -DLLVM_ENABLE_ZSTD=OFF \
    -DLLVM_ENABLE_LIBXML2=OFF -DLLVM_ENABLE_TERMINFO=OFF -DLLVM_ENABLE_LIBEDIT=OFF \
    -DLLVM_ENABLE_FFI=OFF -DLLVM_ENABLE_Z3_SOLVER=OFF -DLLVM_ENABLE_BINDINGS=OFF \
    -DLLVM_ENABLE_LIBCXX=ON -DLLVM_ENABLE_BACKTRACES=OFF -DLLVM_ENABLE_CRASH_OVERRIDES=OFF \
    -DCMAKE_CXX_FLAGS_MINSIZEREL="-Oz -DNDEBUG -ffunction-sections -fdata-sections" >"$B/config.log" 2>&1
# Darwin config-ix assumes the complete Mach MIG umbrella. This header
# tree lacks it. Use LLVM's conditional path in Process and Signals.
sed -i 's/^#define HAVE_MACH_MACH_H 1$/#undef HAVE_MACH_MACH_H/' "$B/build/include/llvm/Config/config.h"
mapfile -t objects <"$here/objects.txt"
ninja -C "$B/build" -j"$jobs" "${objects[@]}" >"$B/ninja.log" 2>&1
(cd "$B/build" && llvm-ar rcsD "$B/reader-new.a" "${objects[@]}")
mv "$B/reader-new.a" "$B/reader.a"
python3 -IB "$here/client.py" "$B"
