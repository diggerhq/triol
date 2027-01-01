#!/bin/sh
# E07 check. Run from anywhere.
#   qa/demos/check.sh          host only (~2 s): unit tests on the A08 mock guest, committed evidence re-verifies
#   qa/demos/check.sh --qemu   also builds the B03 harness and runs real QEMU captures: a screendump through
#                              the tap, a G1-rung cast accepted, and the same cast resubmitted and rejected
# --qemu needs rustup 1.90.0 with aarch64-unknown-none-softfloat and qemu-system-aarch64 offering virt-8.2.
set -eu
cd "$(dirname "$0")/../.."
fail() { echo "CHECK FAIL: $*" >&2; exit 1; }

if [ "${1:-}" = "--qemu" ]; then
    echo "== build B03 harness (stand-in guest until B06/V01 emit T0)"
    cargo build --offline --locked --manifest-path integration/el0/harness/Cargo.toml \
        --target aarch64-unknown-none-softfloat --target-dir build/e07-b03
    E07_ELF=build/e07-b03/aarch64-unknown-none-softfloat/debug/tirol-el0-harness
    export E07_ELF
fi

echo "== unit tests"
python3 -m unittest -v qa.demos.test_demo

echo "== committed evidence re-verifies and the index reproduces"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
cp -R qa/demos/evidence "$tmp/ev"
python3 -m qa.demos.demo --ledger "$tmp/ev/ledger.jsonl" index
diff -u qa/demos/evidence/INDEX.md "$tmp/ev/INDEX.md" || fail "INDEX.md is stale or evidence changed"
diff -u qa/demos/evidence/index.json "$tmp/ev/index.json" || fail "index.json is stale or evidence changed"
python3 - "$tmp/ev/index.json" <<'PY'
import json, sys
rows = json.load(open(sys.argv[1]))["rows"]
got = [(r["status"], r["reason"]) for r in rows]
want = [("accepted", ""), ("accepted", ""), ("rejected", "stale_challenge")]
assert got == want, got
print("evidence: 2 accepted (rung 2 cast, rung 1 screenshot), 1 replay rejected as stale_challenge")
PY

if [ -n "${E07_ELF:-}" ]; then
    echo "== real QEMU: fresh G1-rung cast, then the same cast replayed for the next round"
    L="$tmp/q/ledger.jsonl"; mkdir -p "$tmp/q"
    d="python3 -m qa.demos.demo --ledger $L"
    t1=$($d issue --rung 2 --by check)
    $d capture --ticket "$t1" --out "$tmp/q/$t1" --qemu "$E07_ELF" --timeout 30 --stand-in "B03 harness"
    $d accept "$tmp/q/$t1" --ticket "$t1" --grade pending --evaluator check || fail "fresh capture not accepted"
    t2=$($d issue --rung 2 --by check)
    if $d accept "$tmp/q/$t1" --ticket "$t2" --grade pass --evaluator check; then
        fail "replayed capture accepted"
    fi
    $d index
    grep -q "| 2 | $t2 (ran under $t1) | rejected \`stale_challenge\`" "$tmp/q/INDEX.md" || fail "replay not listed as rejected"
    echo "real QEMU: fresh cast accepted, replay rejected and listed"
fi
echo "CHECK PASS"
