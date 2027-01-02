#!/bin/sh
# L05: build Darwin libc (libsystem_c.dylib, arm64 Mach-O) from Darling's Libc
# fork, brought in through the I01 import pipeline, plus Tirol's overlay.
# Host needs git, python3 and podman; the build itself runs in Containerfile
# (debian:trixie, LLVM 19). Everything lands under $WORK (gitignored).
#   WORK  work directory (default runtime/libc/build)
#   JOBS  parallel jobs (default nproc)
set -eu
HERE=$(cd "$(dirname "$0")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
WORK=${WORK:-$HERE/build}
JOBS=${JOBS:-$(nproc)}
DARLING_REV=2e20fd3dfb6c93ffa52a38288c779be77bd256a0
LOCK=$ROOT/research/darling-userland/submodules.lock
SRC=$WORK/darling
mkdir -p "$WORK/logs"

# 1. Darling at the I02 pin, with only the submodules the core arm64 build
#    needs. Libc is not among them: it comes from step 2.
if [ ! -d "$SRC/.git" ]; then
  git init -q "$SRC"
  git -C "$SRC" remote add origin https://github.com/darlinghq/darling.git
fi
git -C "$SRC" fetch -q --depth 1 origin "$DARLING_REV"
git -C "$SRC" checkout -q -f FETCH_HEAD
for s in $(cat "$HERE/darling-submodules.txt"); do
  GIT_LFS_SKIP_SMUDGE=1 git -C "$SRC" -c protocol.file.allow=never \
    submodule update --init --recursive --depth 1 "src/external/$s" >> "$WORK/logs/submodules.log" 2>&1
  want=$(grep " src/external/$s\$" "$LOCK" | cut -c1-40)
  got=$(git -C "$SRC/src/external/$s" rev-parse HEAD)
  [ "$want" = "$got" ] || { echo "submodule $s at $got, I02 lock says $want"; exit 1; }
done

# 2. Libc through I01: pinned revision, deny scan, per-file licences, A11
#    sidecar. The tree digest must match import/darling-libc.lock.
IMP=$WORK/import/darling-libc
rel=$(python3 -c 'import os,sys; print(os.path.relpath(sys.argv[1], sys.argv[2]))' "$IMP" "$ROOT")
python3 -I "$ROOT/policy/imports/imports.py" --json import "$HERE/import/darling-libc.json" \
  --dest "$rel" > "$WORK/logs/import.json"
python3 -I "$HERE/tools/lock.py" check "$HERE/import/darling-libc.lock" "$WORK/logs/import.json"

# 3. Assemble: imported Libc + Tirol overlay (replacements for the files the
#    import excludes), and one build-time patch to Darling's top CMakeLists.
rm -rf "$SRC/src/external/libc"
cp -a "$IMP" "$SRC/src/external/libc"
cp -a "$HERE/overlay/." "$SRC/src/external/libc/"
sh "$HERE/patches/apply.sh" "$SRC"

# 4. Configure the core component for arm64 and build libsystem_c plus the
#    two siblings that own stat/select (libsystem_kernel) and syslog
#    (libsystem_asl), so exports can be graded as libSystem sees them.
podman build -q -t tirol-l05-darling -f "$HERE/Containerfile" "$HERE" > "$WORK/logs/image.txt"
mkdir -p "$WORK/bld"
podman run --rm -v "$SRC:/src" -v "$WORK/bld:/bld" tirol-l05-darling sh -c "
  cmake -S /src -B /bld -G Ninja -DCMAKE_BUILD_TYPE=Release -DCOMPONENTS=core \
    -DDARLING_ARCHS=arm64 -DDARLING_BUILD_OPENSWIFTUI=OFF -DCMAKE_INSTALL_PREFIX=/usr/local &&
  ninja -C /bld -j $JOBS system_c system_kernel system_asl" > "$WORK/logs/build.log" 2>&1

# 5. Grade (layout and link names with the L05-2 oracle, binary checks).
sh "$HERE/tools/evidence.sh" "$WORK"
