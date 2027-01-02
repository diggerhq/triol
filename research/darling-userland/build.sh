#!/bin/sh
# I02: build Darling's userland as arm64 Mach-O, from a pinned upstream commit.
# Runs inside debian:trixie (see run.sh). Writes everything under $OUT.
#   I02_MACH_DEADLINES=1 selects native CFRunLoop timeout ports
#   OUT     output directory (default /out)
#   JOBS    parallel jobs (default nproc)
#   DARLING_REV  pinned darlinghq/darling commit (default below)
#   COMPONENTS   Darling component set (default cli: core + system + cli)
set -eu
DARLING_REV=${DARLING_REV:-2e20fd3dfb6c93ffa52a38288c779be77bd256a0}
COMPONENTS=${COMPONENTS:-cli}
OUT=${OUT:-/out}
JOBS=${JOBS:-$(nproc)}
SRC=${SRC:-$OUT/src/darling}
HERE=$(cd "$(dirname "$0")" && pwd)
mkdir -p "$OUT/logs"
exec > "$OUT/logs/build.log" 2>&1
set -x

# Submodules Darling's cli component set does not build (GUI, Swift, language
# runtimes, WebKit, emulators). Kept out to save clone time; listed in skip.txt.
SKIP=$(grep -v '^#' "$HERE/skip.txt" | tr '\n' ' ')

if [ ! -d "$SRC/.git" ]; then
  mkdir -p "$(dirname "$SRC")"
  git init -q "$SRC"
  git -C "$SRC" remote add origin https://github.com/darlinghq/darling.git
fi
retry() { for t in 1 2 3 4 5 6; do "$@" && return 0; sleep 15; done; return 1; }
retry git -C "$SRC" fetch -q --depth 1 origin "$DARLING_REV"
git -C "$SRC" checkout -q FETCH_HEAD
test "$(git -C "$SRC" rev-parse HEAD)" = "$DARLING_REV"

want=""
for p in $(git -C "$SRC" config -f .gitmodules --get-regexp 'submodule\..*\.path' | awk '{print $2}'); do
  n=${p#src/external/}
  case " $SKIP " in *" $n "*) continue;; esac
  want="$want $p"
done
# shellcheck disable=SC2086
# Retried: dozens of parallel fetches hit transient network errors; a retry resumes.
for try in 1 2 3 4 5; do
  GIT_LFS_SKIP_SMUDGE=1 git -C "$SRC" -c protocol.file.allow=never submodule update --init --recursive --force --depth 1 --jobs 4 -- $want && break
  [ "$try" = 5 ] && exit 1
  sleep 10
done
# An interrupted earlier run can leave a submodule registered at the right
# commit but with an empty worktree; fail rather than configure against it.
empty=""
for p in $want; do
  [ -n "$(ls -A "$SRC/$p" | grep -vx .git)" ] || empty="$empty $p"
done
[ -z "$empty" ] || { echo "EMPTY SUBMODULES:$empty"; exit 1; }
git -C "$SRC" submodule status > "$OUT/logs/submodules.txt"
# Every top-level submodule must sit at the revision pinned in submodules.lock.
awk '{sub(/^[+ U-]/,"",$1); print $1, $2}' "$OUT/logs/submodules.txt" | diff "$HERE/submodules.lock" - \
  || { echo "SUBMODULE PINS DIFFER from submodules.lock"; exit 1; }

# Only change the pinned, disposable submodule after checking its revision.
case "${I02_MACH_DEADLINES:-0}" in
  0) ;;
  1) python3 -I "$HERE/runloop_timeout.py" "$SRC/src/external/corefoundation/CFRunLoop.c" ;;
  *) echo "I02_MACH_DEADLINES must be 0 or 1"; exit 1 ;;
esac

# LFS content, allowlisted per submodule. Only icu (Unicode data) is fetched;
# swift's LFS files are the prebuilt Apple-built dylibs removed below.
for p in src/external/icu; do
  retry git -C "$SRC/$p" lfs install --local
  retry git -C "$SRC/$p" lfs pull
done

# Policy patch (recorded in README): src/external/swift ships prebuilt Swift
# runtime and overlay dylibs, unmodified from swift.org packages (Apple-built
# binaries, delivered through Git LFS). Tirol takes no prebuilt Apple binaries,
# so they are removed from the scratch tree and their install step is skipped.
# With no Swift toolchain nothing else here builds Swift.
SW="$SRC/src/external/swift"
if [ -f "$SW/prebuilt_install.cmake" ]; then
  find "$SW" -maxdepth 1 -name 'libswift*.dylib' -delete
  sed -i 's|^include(prebuilt_install.cmake)$|# I02: prebuilt Swift dylibs removed (no Apple binaries)|' "$SW/CMakeLists.txt"
  ! grep -q '^include(prebuilt_install.cmake)$' "$SW/CMakeLists.txt"
  # ld64's Swift dylib map then has nothing to map: let configure go on, so a
  # library that really links Swift fails at its own link step and is measured.
  sed -i 's|message(FATAL_ERROR "src/external/swift is present but contains no libswift\*.dylib files")|message(STATUS "I02: no prebuilt Swift dylibs to map")|' "$SRC/cmake/swift_dylib_map.cmake"
  grep -q 'I02: no prebuilt Swift dylibs to map' "$SRC/cmake/swift_dylib_map.cmake"
fi

# Host build dependencies, from Darling's own debian/control (as its CI does).
if [ "${DARLING_APT:-0}" = 1 ]; then
  (cd /tmp && DEBIAN_FRONTEND=noninteractive mk-build-deps -i -r -t "apt-get --no-install-recommends -y" "$SRC/debian/control")
fi

BLD=$OUT/build
mkdir -p "$BLD"
cmake -S "$SRC" -B "$BLD" -G Ninja \
  -DCMAKE_BUILD_TYPE=Release \
  -DCOMPONENTS="$COMPONENTS" \
  -DDARLING_ARCHS=arm64 \
  -DDARLING_BUILD_OPENSWIFTUI=OFF \
  -DCMAKE_INSTALL_PREFIX=/usr/local \
  > "$OUT/logs/configure.log" 2>&1 || { tail -50 "$OUT/logs/configure.log"; exit 1; }

# -k 0: keep going, so one failing library does not hide which others build.
ninja -C "$BLD" -k 0 -j "$JOBS" > "$OUT/logs/ninja.log" 2>&1 && echo BUILD_OK || echo BUILD_PARTIAL
python3 -I "$HERE/inventory.py" "$BLD" "$OUT/inventory.json"
