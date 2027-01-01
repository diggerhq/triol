#!/bin/sh
# P01 capture on the reference Mac. Usage: sh mac-capture.sh TARBALL OUTDIR
# Runs every variant in two sessions (separate work dirs, network denied) and
# compares them. Keep OUTDIR out of Git; copy result.json files into evidence/.
set -u
here=$(cd "$(dirname "$0")" && pwd)
tarball=${1:?tarball}; out=${2:?outdir}
mkdir -p "$out"
exec > "$out/mac.log" 2>&1
set -x
sw_vers; uname -mrs
sysctl hw.model hw.pagesize hw.optional.arm64 sysctl.proc_translated machdep.cpu.brand_string
cc --version | head -1; make --version | head -1; xcrun --show-sdk-version; /usr/bin/python3 --version
shasum -a 256 "$tarball"
/usr/bin/python3 "$here/workload.py" host > "$out/host.json"
rc=0
for s in a b; do
  for v in pass fail-test fail-compile; do
    /usr/bin/python3 "$here/workload.py" run --variant $v --tarball "$tarball" \
      --work "$out/work-$s-$v" --out "$out/$s/$v" --deny-network || rc=1
  done
done
for v in pass fail-test fail-compile; do
  /usr/bin/python3 "$here/workload.py" compare "$out/a/$v/result.json" "$out/b/$v/result.json" || rc=1
done
echo "DONE rc=$rc"
exit $rc
