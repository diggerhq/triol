#!/usr/bin/env bash
# Tirol L15: fetch pinned sources, build libswiftCore + libswiftSwiftOnoneSupport
# for arm64-apple-macosx on a Linux x86_64 host, then build the positive test
# CLI. Everything goes under $WORK (default runtime/swift/work/, git-ignored).
# Needs: git curl tar cmake(>=3.29) ninja perl ed unifdef python3, LLVM
# ld64.lld and llvm-install-name-tool (LLVM 19 tested), libncursesw.so.6.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/.." && pwd)
WORK=${WORK:-$root/work}
pins="$root/pins.tsv"
mkdir -p "$WORK/oss" "$WORK/hostlibs" "$WORK/logs"
cd "$WORK"
log() { echo "== $*"; }

# 1. swift.org toolchain (Linux host compilers; its stdlib is not used).
TC_URL=$(awk -F'\t' '$1=="toolchain"{print $3}' "$pins")
TC_SHA=$(awk -F'\t' '$1=="toolchain"{print $4}' "$pins")
if [ ! -x tc/usr/bin/swiftc ]; then
  log "fetch toolchain"; curl -sSfL -o tc.tar.gz "$TC_URL"
  echo "$TC_SHA  tc.tar.gz" | sha256sum -c -
  mkdir -p tc && tar -xzf tc.tar.gz -C tc --strip-components=1 && rm tc.tar.gz
fi
TC=$WORK/tc/usr
ncurses=$(ldconfig -p 2>/dev/null | awk '/libncursesw.so.6 /{print $NF; exit}')
[ -e "$WORK/hostlibs/libncurses.so.6" ] || ln -s "${ncurses:-/usr/lib/x86_64-linux-gnu/libncursesw.so.6}" "$WORK/hostlibs/libncurses.so.6"
export LD_LIBRARY_PATH=$WORK/hostlibs${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}

# 2. Pinned git sources (tag + commit checked).
fetch() { # name dir url tag commit [sparse paths...]
  local name=$1 dir=$2 url=$3 tag=$4 commit=$5; shift 5
  if [ ! -d "$dir/.git" ]; then
    log "fetch $name $tag"
    if [ $# -gt 0 ]; then
      git clone -q --depth 1 --filter=blob:none --sparse -b "$tag" "$url" "$dir"
      git -C "$dir" sparse-checkout set "$@"
    else
      git clone -q --depth 1 -b "$tag" "$url" "$dir"
    fi
  fi
  local got; got=$(git -C "$dir" rev-parse HEAD)
  [ "$got" = "$commit" ] || { echo "PIN MISMATCH $name: $got != $commit" >&2; exit 1; }
}
while IFS=$'\t' read -r kind name url tag commit; do
  case $kind in
    oss)   fetch "$name" "oss/$name" "$url" "$tag" "$commit" ;;
    swift) fetch "$name" swift "$url" "$tag" "$commit" ;;
    llvm)  fetch "$name" llvm "$url" "$tag" "$commit" libcxx libcxxabi libunwind runtimes cmake llvm/cmake llvm/utils/llvm-lit ;;
  esac
done < <(grep -v '^#' "$pins")

# Existing sparse checkouts predate the compiler-rt input.
if [ ! -f llvm/compiler-rt/lib/builtins/os_version_check.c ]; then
  git -C llvm sparse-checkout add compiler-rt/lib/builtins
fi

# 3. Header-only Darwin sysroot + libc++ headers.
log "sysroot"; "$here/mksysroot.sh" oss sysroot > logs/sysroot.log 2>&1
if [ ! -f build-cxxhdr/build.ninja ]; then
  cmake -G Ninja -S llvm/runtimes -B build-cxxhdr -DLLVM_ENABLE_RUNTIMES="libcxx;libcxxabi" \
    -C llvm/libcxx/cmake/caches/Apple.cmake -DCMAKE_SYSTEM_NAME=Darwin \
    -DCMAKE_C_COMPILER=$TC/bin/clang -DCMAKE_CXX_COMPILER=$TC/bin/clang++ \
    -DCMAKE_C_COMPILER_TARGET=arm64-apple-macosx14.0 -DCMAKE_CXX_COMPILER_TARGET=arm64-apple-macosx14.0 \
    -DCMAKE_OSX_SYSROOT=$WORK/sysroot -DCMAKE_C_COMPILER_WORKS=ON -DCMAKE_CXX_COMPILER_WORKS=ON \
    -DCMAKE_INSTALL_PREFIX=$WORK/sysroot/usr -DLIBCXX_INCLUDE_TESTS=OFF -DLIBCXX_INCLUDE_BENCHMARKS=OFF \
    -DCMAKE_OSX_ARCHITECTURES=arm64 > logs/cxxhdr-cfg.log 2>&1
fi
ninja -C build-cxxhdr install-cxx-headers install-cxxabi-headers > logs/cxxhdr.log 2>&1

# 4. Swift Core runtime (standalone Runtimes/Core build, Apple vendor cache).
log "swift core"
"$TC/bin/clang" -target arm64-apple-macosx27.0 -isysroot "$WORK/sysroot" \
  -Oz -std=c11 -include stdbool.h -fblocks -fvisibility=hidden \
  -c llvm/compiler-rt/lib/builtins/os_version_check.c -o "$WORK/os_version_check.o"
(cd swift && cmake -P Runtimes/Resync.cmake > "$WORK/logs/resync.log" 2>&1)
rm -rf build-core install-core
cmake -G Ninja -S swift/Runtimes/Core -B build-core \
  -DCMAKE_TOOLCHAIN_FILE="$root/cmake/tirol-darwin-arm64.cmake" -DTIROL_SWIFT_TOOLCHAIN=$TC \
  -DTIROL_VERSION_OBJECT="$WORK/os_version_check.o" -DTIROL_SYSROOT=$WORK/sysroot -DTIROL_LD64="$(command -v ld64.lld)" \
  -DCMAKE_OSX_DEPLOYMENT_TARGET=27.0 -DSwiftCore_TARGET_VARIANT_DEPLOYMENT_TARGET=27.0 \
  -C swift/Runtimes/Core/cmake/caches/Vendors/Apple/arm64-MacOSX.cmake \
  -DSwiftCore_ENABLE_BACKTRACING=OFF -DSwiftCore_ENABLE_STDLIB_TRACING=OFF -DSwiftCore_OPTIMIZATION_REMARKS=OFF -DSwiftCore_ENABLE_RUNTIME_FUNCTION_COUNTERS=OFF \
  -DCMAKE_POLICY_DEFAULT_CMP0195=NEW -DCMAKE_INSTALL_NAME_DIR=/usr/lib/swift -DCMAKE_BUILD_WITH_INSTALL_NAME_DIR=ON \
  -DCMAKE_INSTALL_PREFIX=$WORK/install-core > logs/core-cfg.log 2>&1
ninja -C build-core > logs/core-build.log 2>&1
ninja -C build-core install > logs/core-install.log 2>&1

# 5. Positive test CLI (compile + link only; running needs a guest or the Mac).
log "test cli"
rm -rf res out && mkdir -p res out
ln -s "$WORK/install-core/lib/swift" res/macosx
ln -s "$WORK/install-core/lib/swift/shims" res/shims
$TC/bin/swiftc -target arm64-apple-macosx27.0 -sdk sysroot -resource-dir res \
  -ld-path="$(command -v ld64.lld)" -Xclang-linker -mlinker-version=1115 -L sysroot/usr/lib \
  -Xcc -fmodule-map-file=res/shims/module.modulemap \
  "$root/tests/cli/main.swift" -o out/l15cli > logs/cli.log 2>&1
log "done: $WORK/install-core/lib/swift, $WORK/out/l15cli"
