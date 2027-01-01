#!/usr/bin/env bash
# P02 checks. Usage: pilot/executor/check.sh [out-dir]   (from anywhere)
# Builds the accepted F09 guest (trusted fixture) and the three hostile fixtures, runs the
# QEMU scenarios, checks every verdict against vectors/p02-v0.json, then runs each negative
# control (a fault injected into the executor) and requires its named test to fail.
# Needs rustup 1.90.0 with aarch64-unknown-none-softfloat, python3 and qemu-system-aarch64
# (>= 8.2 with virt-8.2 and seccomp for -sandbox). Linux only: isolation is read from /proc.
set -euo pipefail
cd "$(dirname "$0")/../.."
OUT=${1:-build/p02-evidence}
T=aarch64-unknown-none-softfloat
mkdir -p "$OUT"
export P02_GUEST=build/f09/$T/release/tirol-virtio P02_FIXTURES=build/p02-fixtures

echo "== build the F09 guest (trusted fixture) and the hostile fixtures"
cargo build --offline --locked --manifest-path drivers/virtio/Cargo.toml --release --target $T --target-dir build/f09
python3 -I pilot/executor/fixtures.py "$P02_FIXTURES"
python3 -I - "$P02_FIXTURES" pilot/executor/vectors/p02-v0.json <<'PY'
import hashlib, json, os, sys
pins = json.load(open(sys.argv[2]))["fixtures_sha256"]
for n, h in pins.items():
    got = hashlib.sha256(open(os.path.join(sys.argv[1], n), "rb").read()).hexdigest()
    assert got == h, f"{n}: {got} != pinned {h}"
print("fixtures match their pins")
PY

echo "== QEMU scenarios"
P02_EVIDENCE="$OUT" python3 -I -W error::ResourceWarning pilot/executor/test_executor.py
python3 -I - "$OUT/results.json" pilot/executor/vectors/p02-v0.json <<'PY'
import json, sys
got = json.load(open(sys.argv[1]))["cases"]
want = json.load(open(sys.argv[2]))["cases"]
bad = {k: (got.get(k, {}).get("verdict"), v) for k, v in want.items() if got.get(k, {}).get("verdict") != v}
assert not bad, f"verdicts differ (got, want): {bad}"
assert set(got) == set(want), f"cases differ: {sorted(set(got) ^ set(want))}"
print(f"{len(want)} verdicts match vectors/p02-v0.json")
PY

echo "== negative controls: each injected fault must fail its named test"
for m in trust-serial reuse-scratch no-output-limit; do
    t=$(python3 -I -c 'import json,sys;print(json.load(open(sys.argv[1]))["negative_controls"][sys.argv[2]])' \
        pilot/executor/vectors/p02-v0.json "$m")
    if TIROL_P02_MUTATE=$m python3 -I pilot/executor/test_executor.py > "$OUT/neg-$m.log" 2>&1; then
        echo "CHECK FAIL: suite passes with $m"; exit 1
    fi
    grep -q "^FAIL: $t " "$OUT/neg-$m.log" || { echo "CHECK FAIL: $m did not fail $t"; tail -30 "$OUT/neg-$m.log"; exit 1; }
    echo "$m: $t failed as required"
done
echo "CHECK PASS: P02"
