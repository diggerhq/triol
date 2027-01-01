#!/usr/bin/env bash
# F08-5 check: F08's pinned gofmt subject on C06's controlled dynamic path under QEMU.
# Builds the guest inputs (fixtures/build.sh: gofmt from the pinned Go archive, checked
# against runtime/languages/go/gofmt.pin.json, never committed), the kernel variants,
# runs the T0 runner twice against expect/gofmt.json (today's first divergences),
# compares every launch with F08's host oracle and Mac column (tools/compare.py),
# checks the refusal details with the diag build (tools/diag.py), then the negatives.
# Needs rustup 1.90.0 with aarch64-unknown-none-softfloat, python3, curl/tar (or go1.27.4),
# clang and ld64.lld (LLVM 19 or later), qemu-system-aarch64 (virt). Logs: build/logs/.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../.." && pwd)
cd "$here"
T=aarch64-unknown-none-softfloat
LOGS=build/logs
V=vectors/f08-5-v0.json
EXPECT=integration/languages/expect/gofmt.json
fail() { echo "CHECK FAIL: $*" >&2; exit 1; }
rm -rf "$LOGS"; mkdir -p "$LOGS"
export TIROL_F085_FIXTURES="$here/build/fixtures"

echo "== fmt and host tools"
cargo fmt --manifest-path kernel/Cargo.toml -- --check
python3 -m py_compile tools/compare.py tools/diag.py tests/compare_test.py

echo "== comparator (synthetic transcripts: oracle match passes, wrong stdout/exit fails)"
python3 -I tests/compare_test.py > "$LOGS/compare-test.txt" || { cat "$LOGS/compare-test.txt" >&2; fail "compare tests"; }
tail -1 "$LOGS/compare-test.txt"

echo "== fixtures (gofmt from the F08 pin, C04 libSystem, C05 dyld, libresolv stub)"
rm -rf "$TIROL_F085_FIXTURES"
sh fixtures/build.sh "$TIROL_F085_FIXTURES" > "$LOGS/fixtures.txt" 2>&1 \
    || { tail -20 "$LOGS/fixtures.txt" >&2; fail "fixtures"; }
(cd "$TIROL_F085_FIXTURES" && sha256sum gofmt.darwin-arm64 libSystem.B.dylib libresolv.9.dylib dyld ok.go bad.go) \
    | tee "$LOGS/fixtures.sha256"
want=$(python3 -I -c 'import json,sys;print(json.load(open(sys.argv[1]))["subject_sha256"])' "$V")
pinned() { [ "$(sha256sum < "$1" | cut -d' ' -f1)" = "$want" ]; }
pinned "$TIROL_F085_FIXTURES/gofmt.darwin-arm64" || fail "subject is not the F08 pin"

build() {  # features (comma list or -)
    local d=${1//,/_}
    cargo build --offline --locked --manifest-path kernel/Cargo.toml --target $T \
        --target-dir "build/k/$d" $([ "$1" = - ] || echo --features "$1") >/dev/null 2>"$LOGS/build-$d.txt" \
        || { cat "$LOGS/build-$d.txt" >&2; fail "build $1"; }
    echo "built $1"
}
elf() { echo "build/k/${1//,/_}/$T/debug/tirol-languages"; }
t0() {  # elf out
    (cd "$root" && python3 -m qa.runner.t0 qemu "integration/languages/$1" --input-addr 0x41000000 \
        --timeout 240 --expect-file "$EXPECT" --out "integration/languages/$2")
}
echo "== kernel builds"
build -; build diag; build neg-truncated

echo "== QEMU: T0 runner, twice (expect/gofmt.json), then the oracle comparison"
for i in 1 2; do
    out=$(t0 "$(elf -)" "$LOGS/gofmt-$i.json") || fail "run $i: $out"
    echo "run $i: $out"
    python3 -I tools/compare.py "$LOGS/gofmt-$i.json" --json "$LOGS/compare-$i.json" > "$LOGS/compare-$i.txt" \
        || { cat "$LOGS/compare-$i.txt" >&2; fail "compare run $i"; }
done
cat "$LOGS/compare-1.txt"

echo "== QEMU: diag build, refusal details"
python3 -I tools/diag.py "$(elf diag)" --log "$LOGS/diag.txt" || fail "diag"

echo "== negative controls"
if out=$(t0 "$(elf neg-truncated)" "$LOGS/neg-truncated.json"); then fail "neg-truncated accepted: $out"; fi
case "$out" in *"wrong_status"*"T0 FAULT 1 MALFORMED"*) echo "neg-truncated rejected: $out" ;;
    *) fail "neg-truncated rejected for the wrong reason: $out" ;; esac
python3 -I -c 'import sys;b=bytearray(open(sys.argv[1],"rb").read());b[len(b)//2]^=1;open(sys.argv[2],"wb").write(b)' \
    "$TIROL_F085_FIXTURES/gofmt.darwin-arm64" build/neg-subject-byte
if pinned build/neg-subject-byte; then fail "neg-subject-byte accepted"; fi
echo "neg-subject-byte rejected: one flipped byte is not the F08 pin"

echo "CHECK PASS: F08-5 (gofmt reaches named T0 refusals past F08-1; no case completes yet, see README)"
