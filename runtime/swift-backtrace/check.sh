#!/usr/bin/env bash
# Tirol L15-3 gates. Run after tools/build.sh (same WORK). Original (Apache-2.0).
#   WORK=/tmp/l153 ./check.sh
# Prints one PASS / FAIL / BLOCKED line per gate; exit 1 on any FAIL.
# Gates needing the swift stage (L15 toolchain + sysroot) are BLOCKED after
# `build.sh mig` alone.
set -uo pipefail
root=$(cd "$(dirname "$0")" && pwd)
repo=$(cd "$root/../.." && pwd)
W=$(cd "${WORK:-$root/work}" && pwd)
X=$W/src/xnu; G=$W/gen; N=$W/neg; L=$W/logs
TC=$W/l15work/tc/usr/bin; SR=$W/l15work/sysroot
PROBE=("$TC/clang" -target arm64-apple-macosx27.0 -isysroot "$SR")
pin() { awk -F'\t' -v k="$1" '$1==k{print $'"$2"'}' "$root/pins.tsv"; }
fails=0
gate() { # status name detail
  echo "$1 $2${3:+ - $3}"; [ "$1" = FAIL ] && fails=$((fails + 1)); return 0; }
have_swift() { [ -x "$TC/clang" ] && [ -f "$SR/usr/include/mach/mach.h" ]; }

# 1. Inputs: I01 import of bootstrap_cmds; xnu at its pin.
python3 -I "$repo/policy/imports/imports.py" --root "$W/src" check bootstrap_cmds > "$L/i01-check.log" 2>&1 &&
  gate PASS i01-bootstrap_cmds "$(tail -1 "$L/i01-check.log")" || gate FAIL i01-bootstrap_cmds "see $L/i01-check.log"
[ "$(git -C "$X" rev-parse HEAD 2>/dev/null)" = "$(pin defs 5)" ] &&
  gate PASS xnu-pin "$(pin defs 4) $(pin defs 5)" || gate FAIL xnu-pin "not at $(pin defs 5)"

# 2. Host shim values equal xnu's.
python3 -I "$root/tools/shimcheck.py" "$root/host/tirol_mach_host.h" "$X" > "$L/shimcheck.log" 2>&1 &&
  gate PASS host-shim "$(tail -1 "$L/shimcheck.log")" || gate FAIL host-shim "$(grep MISMATCH "$L/shimcheck.log" | head -3 | tr '\n' ' ')"

# 3. Generated set present.
nh=$(ls "$G"/include/mach/*.h 2>/dev/null | wc -l); nu=$(ls "$G"/user/*User.c 2>/dev/null | wc -l)
[ "$nh" = 18 ] && [ "$nu" = 4 ] && gate PASS mig-output "$nh headers, $nu user stubs" || gate FAIL mig-output "$nh headers, $nu user stubs"

# 4. The committed table is what the pinned .defs give.
if python3 -I "$root/tools/migtable.py" derive "$G/cpp" "$repo/policy/provenance/policy.json" > "$L/mig-table.derived.json" &&
   cmp -s "$L/mig-table.derived.json" "$root/vectors/mig-table.json"; then
  gate PASS mig-table-derived "vectors/mig-table.json equals the table derived from the pinned .defs"
else
  gate FAIL mig-table-derived "diff $L/mig-table.derived.json vectors/mig-table.json"
fi

tbl() { python3 -I "$root/tools/migtable.py" check "$root/vectors/mig-table.json" "$1" "${PROBE[@]}"; }
if ! have_swift; then
  for g in mig-table-generated neg-routine-number neg-packing user-stubs backtrace-objects backtrace-symbols needs-mig-headers; do
    gate BLOCKED "$g" "needs tools/build.sh swift (L15 toolchain and sysroot)"
  done
  echo "check: $fails failed"; [ $fails = 0 ]; exit
fi

# 5. Generated headers match the table: every msgh_id, every Request layout.
tbl "$G" > "$L/mig-table.check.log" 2>&1 &&
  gate PASS mig-table-generated "$(tail -1 "$L/mig-table.check.log")" ||
  gate FAIL mig-table-generated "$(grep MISMATCH "$L/mig-table.check.log" | head -3 | tr '\n' ' ')"

# 6. Negative control: task.defs with a skip inserted before task_threads
#    (task_threads and every later routine renumbered) must fail by name.
rm -rf "$N"; mkdir -p "$N"; cp -R "$X/osfmk/mach" "$N/defs-id"
# (task.defs spells it `routine` / #ifdef KERNEL_SERVER / task_threads_from_user( ...)
perl -0pi -e 's/(\nroutine\s*\n#ifdef KERNEL_SERVER\s*\ntask_threads_from_user\s*\()/\nskip;$1/ or die' "$N/defs-id/task.defs"
MIG_DEFS_DIR=$N/defs-id MIG_GEN=$N/gen-id "$root/tools/mig.sh" "$W" > "$L/neg-id.mig.log" 2>&1
tbl "$N/gen-id" > "$L/neg-id.log" 2>&1; rc=$?
if [ $rc = 1 ] && grep -q '^MISMATCH task_threads: msgh_id table 3402, header 3403' "$L/neg-id.log" &&
   ! grep -q '^MISMATCH task_terminate' "$L/neg-id.log"; then
  gate PASS neg-routine-number "rejected: $(grep -c '^MISMATCH task' "$L/neg-id.log") task routines, first $(grep -m1 '^MISMATCH' "$L/neg-id.log" | cut -c10-)"
else
  gate FAIL neg-routine-number "renumbered task.defs not rejected (see $L/neg-id.log)"
fi

# 7. Negative control: mach_vm.h with its request structs packed to 8, not 4.
cp -R "$G" "$N/gen-pack"
sed -i 's/^#pragma pack(4)$/#pragma pack(8)/' "$N/gen-pack/include/mach/mach_vm.h"
tbl "$N/gen-pack" > "$L/neg-pack.log" 2>&1; rc=$?
if [ $rc = 1 ] && grep -q '^MISMATCH mach_vm_allocate: sizeof' "$L/neg-pack.log" &&
   ! grep -q '^MISMATCH task_' "$L/neg-pack.log"; then
  gate PASS neg-packing "rejected: $(grep '^MISMATCH' "$L/neg-pack.log" | cut -d: -f1 | sort -u | wc -l) mach_vm routines, e.g. $(grep -m1 '^MISMATCH mach_vm_allocate' "$L/neg-pack.log" | cut -c10-)"
else
  gate FAIL neg-packing "pack(8) mach_vm.h not rejected (see $L/neg-pack.log)"
fi

# 8. User stubs and backtracing objects (built by tools/compile.sh).
ls "$W"/obj/*User.o > /dev/null 2>&1 && [ "$(ls "$W"/obj/*User.o | wc -l)" = 4 ] &&
  gate PASS user-stubs "4 stubs compiled -Wall -Werror for arm64-apple-macosx" || gate FAIL user-stubs "see $L/stubs.log"
objs=$(ls "$W"/obj/*.cpp.o 2>/dev/null | wc -l)
[ "$objs" = 5 ] && gate PASS backtrace-objects "5 backtracing sources compiled (-c) with L15's commands" ||
  gate FAIL backtrace-objects "$objs of 5 (see $L/compile.log)"
NM=$(command -v llvm-nm || command -v llvm-nm-19 || echo "$TC/llvm-nm")
"$NM" --defined-only "$W"/obj/*.cpp.o > "$L/nm.txt" 2>&1
miss=""
for s in _swift_backtrace_demangle _swift_backtrace_isThunkFunction; do
  grep -qE " T _$s\$" "$L/nm.txt" || miss="$miss $s"
done
[ -z "$miss" ] && gate PASS backtrace-symbols "objects define _swift_backtrace_demangle, _swift_backtrace_isThunkFunction" ||
  gate FAIL backtrace-symbols "missing:$miss"

# 9. Control: CrashHandlerMacOS.cpp does not compile without the generated headers.
cmd=$(grep -m1 'CrashHandlerMacOS.cpp' "$L/compile-commands.txt" || true)
if [ -z "$cmd" ]; then gate FAIL needs-mig-headers "no recorded compile command"; else
  rm -rf "$N/sysroot"; cp -R "$SR" "$N/sysroot"
  for h in "$G"/include/mach/*.h; do rm -f "$N/sysroot/usr/include/mach/$(basename "$h")"; done
  cmd=${cmd//"$SR"/"$N/sysroot"}; cmd=$(echo "$cmd" | sed -E 's/ -MD -MT [^ ]+ -MF [^ ]+//; s/ -o [^ ]+/ -o \/dev\/null/')
  if (cd "$W/l15work/build-core" && eval "$cmd") > "$L/needs-mig.log" 2>&1; then
    gate FAIL needs-mig-headers "compiled without the generated headers"
  else
    gate PASS needs-mig-headers "without them: $(grep -m1 'error:' "$L/needs-mig.log" | sed 's/.*error: //')"
  fi
fi
echo "check: $fails failed"; [ $fails = 0 ]
