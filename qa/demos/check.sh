#!/bin/sh
# E07 check. Run from anywhere.
#   qa/demos/check.sh          host only (~2 s): unit tests on the A08 mock guest, committed evidence re-verifies
#   qa/demos/check.sh --qemu   also builds B06 (integration/raw) and V01 (kernel/bootscreen) and runs real QEMU
#                              captures: B06's G1 cast accepted, the same cast resubmitted and rejected, and V01's
#                              fresh V01 screen accepted and a fixed zero echo rejected as unbound
# --qemu needs rustup 1.90.0 with aarch64-unknown-none-softfloat, qemu-system-aarch64 offering virt-8.2 with
# ramfb, and LLVM (llvm-mc, llvm-objcopy) for B06's payloads.
set -eu
cd "$(dirname "$0")/../.."
fail() { echo "CHECK FAIL: $*" >&2; exit 1; }

if [ "${1:-}" = "--qemu" ]; then
    T=aarch64-unknown-none-softfloat
    echo "== build B06 kernel (integration/raw, the G1 guest) and V01 boot screen (kernel/bootscreen)"
    TIROL_PAYLOADS="$PWD/build/e07-payloads"; export TIROL_PAYLOADS
    (cd integration/raw && OUT="$TIROL_PAYLOADS" sh payloads/build.sh >/dev/null)
    cargo build --offline --locked --manifest-path integration/raw/kernel/Cargo.toml --target $T --target-dir build/e07-b06
    cargo build --offline --locked --manifest-path kernel/bootscreen/Cargo.toml --release --target $T --target-dir build/e07-v01
    cargo build --offline --locked --manifest-path kernel/bootscreen/Cargo.toml --release --target $T --target-dir build/e07-fixed --features skip-input
    E07_FIXED_ELF=build/e07-fixed/$T/release/tirol-bootscreen
    E07_G1_ELF=build/e07-b06/$T/debug/tirol-raw
    E07_V01_ELF=build/e07-v01/$T/release/tirol-bootscreen
    export E07_G1_ELF E07_V01_ELF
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
want = [("accepted", ""), ("rejected", "unbound_challenge"), ("rejected", "stale_challenge")]
assert got == want, got
print("evidence: B06 G1 cast accepted, V01 screen rejected as unbound_challenge, G1 replay rejected as stale_challenge")
PY

if [ -n "${E07_G1_ELF:-}" ]; then
    echo "== real QEMU: fresh B06 G1 cast, the same cast replayed for the next round, V01 screen"
    L="$tmp/q/ledger.jsonl"; mkdir -p "$tmp/q"
    d="python3 -m qa.demos.demo --ledger $L"
    t1=$($d issue --rung 2 --by check)
    $d capture --ticket "$t1" --out "$tmp/q/$t1" --qemu "$E07_G1_ELF" --input-addr 0x41000000 --timeout 60
    $d accept "$tmp/q/$t1" --ticket "$t1" --grade pending --evaluator check || fail "fresh G1 capture not accepted"
    t2=$($d issue --rung 2 --by check)
    if $d accept "$tmp/q/$t1" --ticket "$t2" --grade pass --evaluator check; then
        fail "replayed capture accepted"
    fi
    t3=$($d issue --rung 1 --by check)
    $d capture --ticket "$t3" --out "$tmp/q/$t3" --qemu "$E07_V01_ELF" --input-addr 0x41000000 \
        --at "T0 END" --expect-file qa/demos/expect/boot-screen-proposed.json --timeout 10
    $d accept "$tmp/q/$t3" --ticket "$t3" --grade pending --evaluator check || fail "V01 screen with the challenge echoed not accepted"
    # A08 stops on the wrong echo, before T0 END. Capture earlier so a
    # missing screen cannot mask the challenge-binding rejection.
    t4=$($d issue --rung 1 --by check)
    $d capture --ticket "$t4" --out "$tmp/q/$t4" --qemu "$E07_FIXED_ELF" --input-addr 0x41000000 \
        --at "TIROL READY" --expect-file qa/demos/expect/boot-screen-proposed.json --timeout 10
    grep -qx "T0 DATA 1 1 00000000000000000000000000000000" "$tmp/q/$t4/transcript.txt" || fail "fixed echo missing"
    if $d accept "$tmp/q/$t4" --ticket "$t4" --grade pending --evaluator check; then
        fail "fixed echo accepted"
    fi
    $d index
    grep -q "| 1 | $t4 | rejected \`unbound_challenge\`" "$tmp/q/INDEX.md" || fail "fixed echo not listed as unbound"
    grep -q "| 2 | $t2 (ran under $t1) | rejected \`stale_challenge\`" "$tmp/q/INDEX.md" || fail "replay not listed as rejected"
    grep -q "| 1 | $t3 | accepted" "$tmp/q/INDEX.md" || fail "V01 screen not listed as accepted"
    echo "real QEMU: G1 cast accepted, replay rejected, V01 screen bound and accepted"
fi
echo "CHECK PASS"
