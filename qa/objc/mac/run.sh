#!/usr/bin/env bash
# R05 reference capture on an Apple-silicon Mac (Xcode command line tools).
# Builds the same test sources against the system libobjc, runs each test in its own
# process, writes mac/captured/<test>.txt and prints a per-test diff against expected/.
# Usage: qa/objc/mac/run.sh [OUT]   (OUT default: qa/objc/build/mac, ignored by Git)
# Copy captured/*.txt over expected/ only after reading every diff.
set -euo pipefail
here=$(cd "$(dirname "$0")/.." && pwd)
out=${1:-$here/build/mac}
mkdir -p "$out/obj" "$out/captured"
python3 -I "$here/tools/suite.py" gen --out "$out"
cc=(xcrun clang -arch arm64 -mmacosx-version-min=14.0 -O1 -I "$here/include" -I "$here/tests")
objs=()
for f in "$here"/tests/*.m "$out/gen/dispatch.c"; do
  o="$out/obj/$(basename "$f").o"
  flags=(-fobjc-exceptions -fexceptions -fblocks)
  case "$(basename "$f")" in arc_*) flags+=(-fobjc-arc);; esac
  "${cc[@]}" "${flags[@]}" -c "$f" -o "$o"; objs+=("$o")
done
"${cc[@]}" -dynamiclib -o "$out/objc-tests.dylib" "${objs[@]}" -lobjc
"${cc[@]}" -o "$out/driver" "$here/mac/driver.c" -lobjc
pass=0; fail=0
for t in $(python3 -I "$here/tools/suite.py" list); do
  "$out/driver" "$out/objc-tests.dylib" "$t" > "$out/captured/$t.txt" 2> "$out/captured/$t.err" || true
  if diff -u "$here/expected/$t.txt" "$out/captured/$t.txt" > "$out/captured/$t.diff"; then
    pass=$((pass+1)); echo "same    $t"
  else
    fail=$((fail+1)); echo "DIFFERS $t"; cat "$out/captured/$t.diff"
  fi
done
echo "mac capture: $pass same, $fail differ; captures in $out/captured"
