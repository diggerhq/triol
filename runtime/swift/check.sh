#!/usr/bin/env bash
# Tirol L15 check: host-side static checks of the built Swift runtime and the
# positive test CLI, plus negative controls that must make each check fail.
# Usage: check.sh [WORK]   (WORK as used by tools/build.sh; default ./work)
# Running the CLI needs a Darwin guest or the reference Mac: not done here.
set -uo pipefail
root=$(cd "$(dirname "$0")" && pwd)
WORK=${1:-${WORK:-$root/work}}
LIB=$WORK/install-core/lib/swift
CORE=$LIB/libswiftCore.dylib
ONONE=$LIB/libswiftSwiftOnoneSupport.dylib
CLI=$WORK/out/l15cli
ABI=$WORK/swift/test/abi
tmp=$(mktemp -d); trap 'rm -rf "$tmp"' EXIT
fails=0
pass() { echo "PASS $*"; }
fail() { echo "FAIL $*"; fails=$((fails+1)); }
for t in llvm-otool llvm-nm llvm-objdump llvm-install-name-tool; do command -v $t >/dev/null || { echo "missing tool $t"; exit 2; }; done

# -- checks as functions so negative controls can call them on bad inputs --
chk_pins() { # all sources at the pinned commit
  local bad=0
  while IFS=$'\t' read -r kind name url tag commit; do
    case $kind in oss) d=$WORK/oss/$name;; swift) d=$WORK/swift;; llvm) d=$WORK/llvm;; *) continue;; esac
    [ "$(git -C "$d" rev-parse HEAD 2>/dev/null)" = "$commit" ] || { echo "  pin mismatch: $name"; bad=1; }
  done < <(grep -v '^#' "$root/pins.tsv")
  return $bad
}
chk_id() { # dylib install name + compatibility version (dyld refuses < 1.0.0)
  local f=$1 want=$2 line
  line=$(llvm-otool -L "$f" | sed -n 2p)
  [[ $line == *"$want (compatibility version 1.0.0,"* ]] || { echo "  got: $line"; return 1; }
}
chk_deps() { # exact set of load commands
  local f=$1; shift
  diff <(llvm-otool -L "$f" | tail -n +3 | awk '{print $1}' | sort) <(printf '%s\n' "$@" | sort) >/dev/null
}
chk_platform() { # arm64 dylib for macOS 27.0 (zippered with Mac Catalyst)
  local f=$1 out
  out=$(llvm-otool -l "$f")
  grep -q 'ARM64 .*DYLIB' <<<"$(llvm-otool -hv "$f")" || return 1
  grep -A4 LC_BUILD_VERSION <<<"$out" | grep 'platform 1' >/dev/null || return 1
  grep -A4 LC_BUILD_VERSION <<<"$out" | grep -A2 'platform 1' | grep 'minos 27.0' >/dev/null || return 1
  grep -A4 LC_BUILD_VERSION <<<"$out" | grep 'platform 6' >/dev/null
}
chk_abi() { # exports vs upstream baseline; $1 = exported symbol list
  local ours=$1 T=$ABI/macOS/arm64/stdlib.swift B=$ABI/Inputs/macOS/arm64/stdlib/baseline
  sed -n 's/^Removed: //p' "$T" | sort -u > "$tmp/removed"
  { comm -23 <(sort -u "$B") "$tmp/removed"; sed -n 's/^Added: //p' "$T"; } | sort -u > "$tmp/expected"
  comm -23 "$tmp/expected" <(sort -u "$ours") > "$tmp/missing"
  grep -v '^#' "$root/tests/abi-known-missing.tsv" | cut -f1 | sort -u > "$tmp/known"
  comm -23 "$tmp/missing" "$tmp/known" > "$tmp/unexpected_missing"
  comm -13 "$tmp/expected" <(sort -u "$ours") | grep -v '^\$ld\$' > "$tmp/extra"
  echo "  expected $(wc -l < "$tmp/expected"), missing $(wc -l < "$tmp/missing") (known $(wc -l < "$tmp/known")), extra $(wc -l < "$tmp/extra")"
  [ ! -s "$tmp/unexpected_missing" ] && [ ! -s "$tmp/extra" ] || { head -5 "$tmp/unexpected_missing" "$tmp/extra" | sed 's/^/  /'; return 1; }
}
chk_imports() { # every symbol the CLI binds from libswiftCore is exported by it; $1 = import list
  comm -23 <(sort -u "$1") <(llvm-nm -gU -j "$CORE" | sort -u) > "$tmp/unresolved"
  [ ! -s "$tmp/unresolved" ] || { head -5 "$tmp/unresolved" | sed 's/^/  /'; return 1; }
}

# LLD can emit a pointer rebase for an absolute Swift refcount. Match the
# decoded target, since the encoded word also contains the chain stride.
chk_refcount() {
  awk -v value="$1" '
    $5 == "rebase" {
      if (tolower($NF) == value || $NF !~ /^0x[[:xdigit:]]+$/) bad = 1
      ++count
    }
    END { exit (bad || !count) }
  ' "$2"
}

# -- positive checks --
[ -f "$CORE" ] && [ -f "$ONONE" ] && [ -f "$CLI" ] || { echo "FAIL products missing under $WORK (run tools/build.sh)"; exit 1; }
chk_pins && pass "P1 sources at pinned commits" || fail "P1 pins"
chk_platform "$CORE" && chk_platform "$ONONE" && pass "P2 arm64 dylibs, LC_BUILD_VERSION macos 27.0 + maccatalyst" || fail "P2 platform"
chk_id "$CORE" /usr/lib/swift/libswiftCore.dylib && chk_id "$ONONE" /usr/lib/swift/libswiftSwiftOnoneSupport.dylib \
  && pass "P3 install names /usr/lib/swift/*, compatibility version 1.0.0" || fail "P3 install name/version"
chk_deps "$CORE" /usr/lib/libobjc.A.dylib /usr/lib/libc++.1.dylib /usr/lib/libSystem.B.dylib \
  && chk_deps "$ONONE" /usr/lib/swift/libswiftCore.dylib /usr/lib/libobjc.A.dylib /usr/lib/libSystem.B.dylib \
  && pass "P4 load commands: libobjc, libc++, libSystem only" || fail "P4 deps"
llvm-nm -gU -j "$CORE" > "$tmp/exports"
grep -qx '_OBJC_CLASS_$__TtCs12_SwiftObject' "$tmp/exports" && grep -qx '_swift_unknownObjectRetain' "$tmp/exports" \
  && grep -q __objc_imageinfo <<<"$(llvm-objdump --macho --section-headers "$CORE")" \
  && pass "P5 ObjC interop: SwiftObject ObjC class, unknownObject entry points, __objc_imageinfo" || fail "P5 objc interop"
chk_abi "$tmp/exports" && pass "P6 exports match upstream macOS arm64 ABI baseline (known gaps listed)" || fail "P6 ABI"
llvm-nm -m -u "$CLI" | grep 'from libswiftCore)' | awk '{print $(NF-2)}' > "$tmp/imports"
[ -s "$tmp/imports" ] && grep -q 'ARM64 .*EXECUTE' <<<"$(llvm-otool -hv "$CLI")" \
  && grep -Eq 'sdk 27\.0$' <<<"$(llvm-objdump --macho --all-headers "$CLI" | grep -A4 LC_BUILD_VERSION)" && chk_imports "$tmp/imports" \
  && pass "P7 test CLI is arm64 Mach-O, sdk 27.0; all $(wc -l < "$tmp/imports") libswiftCore imports resolve" || fail "P7 CLI imports"

absolute=$(llvm-objdump --macho --exports-trie "$CORE" |
  awk '$2 == "__swiftImmortalRefCount" && $3 == "[absolute]" {print tolower($1)}')
if [[ $absolute =~ ^0x[0-9a-f]+$ ]] && llvm-objdump --macho --dyld-info "$CORE" > "$tmp/fixups" &&
   chk_refcount "$absolute" "$tmp/fixups"; then
  pass "P8 no chained rebase of the absolute immortal reference count"
else
  fail "P8 invalid or unavailable Swift Core refcount fixups"
fi

# These compiler helpers must be local definitions, never libSystem imports.
if llvm-nm "$CORE" > "$tmp/names" &&
   grep -Eq '^[[:xdigit:]]+ t ___isPlatformVersionAtLeast$' "$tmp/names" &&
   grep -Eq '^[[:xdigit:]]+ t ___isPlatformOrVariantPlatformVersionAtLeast$' "$tmp/names"; then
  pass "P9 private platform availability helpers"
else
  fail "P9 platform helper missing or not private"
fi

# -- negative controls: each check must reject a bad input --
cp "$CORE" "$tmp/bad.dylib" && llvm-install-name-tool -id @rpath/libswiftCore.dylib "$tmp/bad.dylib" 2>/dev/null
chk_id "$tmp/bad.dylib" /usr/lib/swift/libswiftCore.dylib >/dev/null && fail "N1 @rpath install name accepted" || pass "N1 wrong install name rejected"
chk_deps "$CORE" /usr/lib/libobjc.A.dylib /usr/lib/libSystem.B.dylib && fail "N2 missing libc++ dep accepted" || pass "N2 wrong dependency set rejected"
grep -v '^_\$sSS5countSivg$' "$tmp/exports" > "$tmp/exports-minus"
chk_abi "$tmp/exports-minus" >/dev/null && fail "N3 ABI gap (String.count getter) accepted" || pass "N3 ABI gap rejected"
{ cat "$tmp/imports"; echo '_swift_tirolNotARuntimeEntryPoint'; } > "$tmp/imports-plus"
chk_imports "$tmp/imports-plus" >/dev/null && fail "N4 unresolved runtime import accepted" || pass "N4 unresolved runtime import rejected"

awk -v value="$absolute" '$5 == "rebase" && !changed { $NF=value; changed=1 } { print }' "$tmp/fixups" > "$tmp/bad-fixups" &&
  ! chk_refcount "$absolute" "$tmp/bad-fixups" && pass "N5 refcount rebase rejected" || fail "N5 refcount rebase accepted"

echo "BLOCKED R1 run CLI and compare with the reference Mac (needs Darwin guest with dyld/libobjc/libSystem, or the Mac)"
echo "BLOCKED R2 metadata/ABI-version refusal at load time (needs execution; see README)"
[ $fails -eq 0 ] && echo "CHECK PASS: L15 (host static checks; runtime evidence blocked)" || { echo "CHECK FAIL: L15 ($fails)"; exit 1; }
