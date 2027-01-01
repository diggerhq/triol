#!/usr/bin/env bash
# Tirol L15-3: generate the MIG Mach headers and user stubs Swift's macOS
# backtracer needs, then compile Swift's runtime backtracing sources against
# them for arm64-apple-macosx (-c, no link). Everything goes under $WORK
# (default runtime/swift-backtrace/work/, git-ignored). Original (Apache-2.0).
#
#   WORK=/tmp/l153 tools/build.sh mig     # I01 import + migcom + headers/stubs (light)
#   WORK=/tmp/l153 tools/build.sh swift   # + L15's sysroot and toolchain, compile (heavy)
#
# mig needs: git python3 clang bison flex. swift also needs what L15's
# tools/build.sh needs (cmake ninja perl ed unifdef curl lld llvm libncursesw6).
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/.." && pwd)
repo=$(cd "$root/../.." && pwd)
WORK=${WORK:-$root/work}
stage=${1:-mig}
mkdir -p "$WORK/src" "$WORK/logs"; WORK=$(cd "$WORK" && pwd)
pin() { awk -F'\t' -v k="$1" '$1==k{print $'"$2"'}' "$root/pins.tsv"; }
log() { echo "== $*"; }

# 1. bootstrap_cmds through I01 (pinned commit, deny scan, SPDX per file).
if [ ! -f "$WORK/src/bootstrap_cmds/PROVENANCE.json" ]; then
  log "I01 import bootstrap_cmds $(pin mig 4)"
  python3 -I "$repo/policy/imports/imports.py" --json --root "$WORK/src" \
    import "$root/imports/bootstrap_cmds.json" --dest bootstrap_cmds > "$WORK/logs/i01-bootstrap_cmds.json"
fi
python3 -I "$repo/policy/imports/imports.py" --root "$WORK/src" check bootstrap_cmds > "$WORK/logs/i01-check.log"

# 2. xnu .defs and Libsyscall mach headers at the pinned commit. Not through
#    I01: its deny scan rejects xnu's OSREFERENCE header (README, Stubs).
X=$WORK/src/xnu
if [ ! -d "$X/.git" ]; then
  log "fetch xnu $(pin defs 4)"
  git clone -q -c advice.detachedHead=false --depth 1 --filter=blob:none --sparse -b "$(pin defs 4)" "$(pin defs 3)" "$X"
  git -C "$X" sparse-checkout set osfmk/mach osfmk/mach_debug libsyscall/mach libsyscall/xcodescripts
fi
[ "$(git -C "$X" rev-parse HEAD)" = "$(pin defs 5)" ] || { echo "PIN MISMATCH xnu" >&2; exit 1; }

# 3. migcom, headers, user stubs.
log "mig"; "$here/mig.sh" "$WORK"
[ "$stage" = mig ] && exit 0

# L15's build wants ld64.lld and llvm-install-name-tool on PATH; Debian ships
# them versioned (ld64.lld-19). Link them under WORK/bin when needed.
mkdir -p "$WORK/bin"; export PATH=$WORK/bin:$PATH
for t in ld64.lld llvm-install-name-tool; do
  command -v "$t" > /dev/null || for v in 21 20 19; do
    command -v "$t-$v" > /dev/null && { ln -sf "$(command -v "$t-$v")" "$WORK/bin/$t"; break; }
  done
done

# 4. L15 at its pinned commit: its pins, sysroot script and toolchain file.
L15=$WORK/l15
if [ ! -f "$L15/.commit" ]; then
  log "fetch L15 $(pin l15 5)"
  rm -rf "$L15"; mkdir -p "$L15"
  git -C "$repo" cat-file -e "$(pin l15 5)^{commit}" 2>/dev/null ||
    git -C "$repo" fetch -q --depth 1 origin "$(pin l15 5)"
  git -C "$repo" archive "$(pin l15 5)" runtime/swift | tar -x -C "$L15" --strip-components=2
  pin l15 5 > "$L15/.commit"
fi
log "L15 build (fetch pins, sysroot, libc++ headers, Runtimes/Core configure)"
WORK_L15=$WORK/l15work "$here/l15-configure.sh" "$L15" "$WORK" > "$WORK/logs/l15.log" 2>&1 ||
  { tail -30 "$WORK/logs/l15.log"; exit 1; }
log "compile backtracing sources"
"$here/compile.sh" "$WORK"
