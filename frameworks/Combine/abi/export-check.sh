#!/usr/bin/env bash
# Build the pinned OpenCombine as a module named Combine with library
# evolution and compare its exported Swift symbols with the Combine symbols
# the E01 corpus binds (abi/combine-binds.json).
# Fails if any symbol recorded as "exported" is no longer exported, or if a
# recorded "missing" one now appears (so the facts file stays true).
# Usage: export-check.sh [opencombine-dir]   (needs swift, nm, python3)
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
src="${1:-$here/../third_party/OpenCombine}"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
cp -r "$src" "$work/oc"
cd "$work/oc"
# The pin declares tools 6.3; the Debian toolchain is 6.0.3 and builds it unchanged otherwise.
sed -i '1s/6\.3/6.0/' Package.swift
mv Sources/OpenCombine Sources/Combine
grep -rlE '\bOpenCombine\.' Sources/Combine | xargs -r sed -i -E 's/\bOpenCombine\./Combine./g'
sed -i 's/"OpenCombine"/"Combine"/g; /^        openCombineTestsTarget,$/d; s/\.library(name: "Combine", targets/.library(name: "Combine", type: .dynamic, targets/' Package.swift
swift build -c release --product Combine -Xswiftc -enable-library-evolution >"$work/build.log" 2>&1 \
  || { tail -30 "$work/build.log"; echo "FAIL abi: build"; exit 1; }
nm -D --defined-only .build/release/libCombine.so | awk '{print $3}' | grep '^\$s.*7Combine' | sort -u >"$work/exported.txt"
python3 -I - "$here/combine-binds.json" "$work/exported.txt" <<'PY'
import json, sys
doc = json.load(open(sys.argv[1]))
exp = set(l.strip() for l in open(sys.argv[2]))
bad = 0
for s in doc["symbols"]:
    now = "exported" if s["symbol"] in exp else "missing"
    if now != s["opencombine_as_combine"]:
        bad += 1
        print(f"ABI-DRIFT {s['symbol']} recorded={s['opencombine_as_combine']} now={now}")
n = len(doc["symbols"]); e = sum(s["symbol"] in exp for s in doc["symbols"])
print(f"abi: {e}/{n} corpus Combine symbols exported by OpenCombine-as-Combine ({len(exp)} exported in total)")
sys.exit(1 if bad else 0)
PY
