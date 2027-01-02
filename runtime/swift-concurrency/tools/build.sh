#!/usr/bin/env bash
# Tirol L16-1: build libswift_Concurrency.dylib for arm64-apple-macosx on a
# Linux x86_64 host, global executor on dispatch, linked against L15's
# libswiftCore (as a TBD) and R02's libdispatch (as a TBD).
#
#   tools/build.sh            everything under $WORK (default runtime/swift-concurrency/work/)
#   CLEAN=1 tools/build.sh    drop the Concurrency build first (inputs are kept)
#
# Output: $WORK/out/libswift_Concurrency.dylib and $WORK/out/build.json.
# Needs what L15 needs (git curl cmake>=3.29 ninja perl ed unifdef python3,
# LLVM 19 ld64.lld, llvm-nm, llvm-otool, clang; libncursesw.so.6).
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/.." && pwd)
repo=$(git -C "$root" rev-parse --show-toplevel)
WORK=${WORK:-$root/work}
mkdir -p "$WORK/refs" "$WORK/logs" "$WORK/out" "$WORK/tbd"
log() { echo "== $*"; }
pin() { awk -F'\t' -v n="$1" '$1=="worker" && $2==n {print $'"$2"'}' "$root/pins.tsv"; }
LD64=$(command -v ld64.lld)
export ZERO_AR_DATE=1   # no object mtimes in the N_OSO debug map (reproducible link)

# 1. Unmerged predecessors at their pinned worker commits (STUB until merged).
for n in L15 R02 L16; do
  c=$(pin $n 4); p=$(pin $n 5)
  if [ ! -d "$WORK/refs/$n/$p" ]; then
    log "ref $n $c"
    git -C "$repo" cat-file -e "$c^{commit}" 2>/dev/null || git -C "$repo" fetch -q origin "$c"
    rm -rf "$WORK/refs/$n" && mkdir -p "$WORK/refs/$n"
    git -C "$repo" archive "$c" -- "$p" | tar -x -C "$WORK/refs/$n"
  fi
done
L15=$WORK/refs/L15/runtime/swift
R02=$WORK/refs/R02/runtime/dispatch

# 2. L15: toolchain, pinned swift tag, sysroot, libswiftCore (its own build script).
if [ ! -f "$WORK/l15/install-core/lib/swift/libswiftCore.dylib" ]; then
  log "L15 build (about 15 min)"; WORK=$WORK/l15 "$L15/tools/build.sh" > "$WORK/logs/l15.log" 2>&1
fi
W15=$WORK/l15
export LD_LIBRARY_PATH=$W15/hostlibs${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}
SWIFT=$W15/swift
TC=$W15/tc/usr
# L15's swift pin must be the tag our I01 spec names.
spec_rev=$(python3 -I -c 'import json,sys;print(json.load(open(sys.argv[1]))["revision"])' "$root/import/swift-concurrency.json")
[ "$(git -C "$SWIFT" rev-parse HEAD)" = "$spec_rev" ] || { echo "L15 swift pin != spec revision" >&2; exit 1; }

# 3. libswiftCore.tbd from L15's built dylib.
python3 -I "$here/tbd.py" dylib llvm-nm "$W15/install-core/lib/swift/libswiftCore.dylib" "$WORK/tbd/libswiftCore.tbd"

# 4. Import through I01 (git-ignored destination), then require that every
#    Concurrency source the build compiles is byte-identical to the import.
#    --policy-stub: STUB until A11's allowlist lists Apache-2.0 WITH Swift-exception.
dest_rel=${WORK#"$repo"/}/import
case $dest_rel in /*) echo "WORK must be inside the repo for the I01 import" >&2; exit 1;; esac
log "I01 import"
python3 -I "$here/import.py" "$root/import/swift-concurrency.json" "$SWIFT" "$dest_rel" --policy-stub --json > "$WORK/logs/import.json"
python3 -I - "$repo/$dest_rel" "$SWIFT/Runtimes/Core/Concurrency" <<'EOF'
import os, sys, filecmp
imp, tree = sys.argv[1], sys.argv[2]
bad = []
for d, _, fs in os.walk(tree):
    for f in fs:
        rel = os.path.relpath(os.path.join(d, f), tree)
        cands = [os.path.join(imp, "stdlib/public/Concurrency", rel), os.path.join(imp, "Runtimes/Core/Concurrency", rel)]
        if not any(os.path.exists(c) and filecmp.cmp(c, os.path.join(d, f), shallow=False) for c in cands):
            bad.append(rel)
if bad:
    sys.exit("NOT_IMPORTED: build sources differ from the I01 import: " + " ".join(sorted(bad)[:20]))
print("build sources == I01 import")
EOF

# 5. Sysroot: L15's, with our link stubs (tests/stubs/tbd: L15's names plus the
#    Concurrency imports; libdispatch = R02's exports + tests/stubs/dispatch-gap.txt).
rm -rf "$WORK/sysroot" && cp -a "$W15/sysroot" "$WORK/sysroot"
mkdir -p "$WORK/sysroot/usr/lib/system"
for k in libSystem:libSystem.B libc++:libc++.1 libobjc:libobjc.A; do
  cp "$root/tests/stubs/tbd/${k%%:*}.tbd" "$WORK/sysroot/usr/lib/${k#*:}.tbd"
  cp "$root/tests/stubs/tbd/${k%%:*}.tbd" "$WORK/sysroot/usr/lib/${k%%:*}.tbd"
done
cp "$root/tests/stubs/tbd/system/libdispatch.tbd" "$WORK/sysroot/usr/lib/system/libdispatch.tbd"

# 6. Runtimes/Core with Concurrency on, dispatch global executor.
B=$WORK/build-conc
[ "${CLEAN:-0}" = 1 ] && rm -rf "$B"
mkdir -p "$B"
python3 -I "$here/executor.py" "$SWIFT/Runtimes/Core/Concurrency" "$B"
if [ ! -f "$B/build.ninja" ] || ! grep -Fq -- "-ivfsoverlay $B/executor.json" "$B/CMakeCache.txt"; then
  log "configure"
  cmake -G Ninja -S "$SWIFT/Runtimes/Core" -B "$B" \
    -DCMAKE_TOOLCHAIN_FILE="$L15/cmake/tirol-darwin-arm64.cmake" -DTIROL_SWIFT_TOOLCHAIN=$TC \
    -DTIROL_SYSROOT="$WORK/sysroot" -DTIROL_LD64="$LD64" \
    -DCMAKE_OSX_DEPLOYMENT_TARGET=27.0 -DSwiftCore_TARGET_VARIANT_DEPLOYMENT_TARGET=27.0 \
    -C "$SWIFT/Runtimes/Core/cmake/caches/Vendors/Apple/arm64-MacOSX.cmake" \
    -DSwiftCore_ENABLE_BACKTRACING=OFF -DSwiftCore_ENABLE_STDLIB_TRACING=OFF -DSwiftCore_OPTIMIZATION_REMARKS=OFF \
    -DSwiftCore_ENABLE_RUNTIME_FUNCTION_COUNTERS=OFF \
    -DSwiftCore_ENABLE_CONCURRENCY=ON -DSwiftCore_CONCURRENCY_GLOBAL_EXECUTOR=dispatch \
    -DCMAKE_CXX_FLAGS="-ivfsoverlay $B/executor.json" \
    -DCMAKE_POLICY_DEFAULT_CMP0195=NEW -DCMAKE_INSTALL_NAME_DIR=/usr/lib/swift -DCMAKE_BUILD_WITH_INSTALL_NAME_DIR=ON \
    -DCMAKE_INSTALL_PREFIX="$WORK/install-conc" > "$WORK/logs/conc-cfg.log" 2>&1
fi
log "build swift_Concurrency (about 10 min clean)"
ninja -C "$B" swift_Concurrency > "$WORK/logs/conc-build.log" 2>&1

# 7. Final link against L15's libswiftCore TBD instead of the in-tree swiftCore
#    target (same command otherwise), into $WORK/out.
cmd=$(ninja -C "$B" -t commands Concurrency/libswift_Concurrency.dylib | tail -n 1)
out=$WORK/out/libswift_Concurrency.dylib
case $cmd in *" Core/libswiftCore.dylib"*) ;; *) echo "link command has no Core/libswiftCore.dylib" >&2; exit 1;; esac
cmd=${cmd/" Core/libswiftCore.dylib"/" $WORK/tbd/libswiftCore.tbd"}
cmd=${cmd/"-o Concurrency/libswift_Concurrency.dylib"/"-o $out"}
case $cmd in *"-o $out "*) ;; *) echo "unexpected Concurrency output path" >&2; exit 1;; esac
printf '%s\n' "$cmd" > "$WORK/logs/link.cmd"
log "link against L15 libswiftCore.tbd"
(cd "$B" && sh -c "$cmd") > "$WORK/logs/link.log" 2>&1
sha=$(sha256sum "$out" | cut -d' ' -f1)
python3 -I - "$WORK/out/build.json" "$sha" "$(git -C "$SWIFT" rev-parse HEAD)" <<'EOF'
import json, sys
json.dump({"v": 0, "artifact": "libswift_Concurrency.dylib", "sha256": sys.argv[2],
           "swift_revision": sys.argv[3]}, open(sys.argv[1], "w"), indent=1)
EOF
log "done: $out sha256 $sha"
