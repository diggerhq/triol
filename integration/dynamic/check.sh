#!/usr/bin/env bash
# C06 check: controlled dynamic execution on the G1 kernel. Builds the guest images
# (fixtures/build.sh) and every kernel variant, runs them under QEMU with the T0
# runner (fresh challenge per run), checks the diag evidence, requires every negative
# control to be rejected for its own reason, runs public signature checks and
# reruns the B06 raw gate.
# Needs rustup 1.90.0 with aarch64-unknown-none-softfloat, python3, clang and ld64.lld
# (LLVM 19 or later), qemu-system-aarch64 (virt-8.2). No guest code runs on the host.
# Logs land in integration/dynamic/build/logs/. C06_SKIP_RAW=1 skips the raw gate.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../.." && pwd)
cd "$here"
T=aarch64-unknown-none-softfloat
ELF=debug/tirol-dynamic
LOGS=build/logs
V=vectors/c06-v0.json
EXPECT=integration/dynamic/expect/dynamic.json
fail() { echo "CHECK FAIL: $*" >&2; exit 1; }
rm -rf "$LOGS"; mkdir -p "$LOGS"
export TIROL_C06_FIXTURES="$here/build/fixtures"

echo "== fmt"
cargo fmt --manifest-path kernel/Cargo.toml -- --check
python3 -m py_compile tools/diag.py tools/malform.py

echo "== fixtures (guest images, rebuilt from source every run)"
rm -rf "$TIROL_C06_FIXTURES"
sh fixtures/build.sh "$TIROL_C06_FIXTURES" > "$LOGS/fixtures.txt" 2>&1 \
    || { cat "$LOGS/fixtures.txt" >&2; fail "fixtures"; }
(cd "$TIROL_C06_FIXTURES" && sha256sum *) | tee "$LOGS/fixtures.sha256"

variants=$(python3 - "$V" <<'PY'
import json, sys
v = json.load(open(sys.argv[1]))
for r in v["runs"] + v["diag"] + v["negatives"] + v["diag_negatives"]:
    print(r["features"].replace(" ", ",") or "-")
PY
)
build() {  # features (comma list or -)
    local d=${1//,/_}
    cargo build --offline --locked --manifest-path kernel/Cargo.toml --target $T \
        --target-dir "build/k/$d" $([ "$1" = - ] || echo --features "$1") >/dev/null 2>"$LOGS/build-$d.txt" \
        || { cat "$LOGS/build-$d.txt" >&2; fail "build $1"; }
}
echo "== kernel builds"
for f in $(echo "$variants" | sort -u); do build "$f"; echo "built ${f}"; done
elf() { local f=${1:--}; f=${f//,/_}; f=${f// /_}; echo "build/k/$f/$T/$ELF"; }
t0() {  # elf out
    (cd "$root" && python3 -m qa.runner.t0 qemu "integration/dynamic/$1" --input-addr 0x41000000 \
        --expect-file "$EXPECT" --out "integration/dynamic/$2")
}

echo "== QEMU: positive runs through the T0 runner (same ELF, two challenges)"
for i in 1 2; do
    out=$(t0 "$(elf -)" "$LOGS/dynamic-$i.json") || fail "dynamic run $i: $out"
    echo "dynamic run $i: $out"
done
python3 - "$LOGS" <<'PY'
import json, sys
a, b = (json.load(open(f"{sys.argv[1]}/dynamic-{i}.json")) for i in (1, 2))
if a["challenge"] == b["challenge"] or a["profile"]["elf_sha256"] != b["profile"]["elf_sha256"]:
    sys.exit("dynamic runs must use one ELF and two different challenges")
print(f"dynamic: same ELF, outputs {a['challenge']} and {b['challenge']} (each equals its input)")
PY

echo "== QEMU: diag evidence (own driver; the T0 runner rejects these builds)"
python3 tools/diag.py dynamic "$(elf diag)" --log "$LOGS/diag-dynamic.txt" || fail "diag dynamic"

echo "== QEMU: compiler-protected returns through shared startup"
python3 -I tools/protected.py
python3 -I tools/abort.py

echo "== QEMU: negative controls (each must be rejected, with its own reason)"
python3 - "$V" <<'PY' > build/negs.txt
import json, sys
v = json.load(open(sys.argv[1]))
for r in v["negatives"]:
    print("t0", r["name"], r["features"].replace(" ", ",") or "-", r["reason"], "|" + r["got"] + "|")
for r in v["diag_negatives"]:
    print("diag", r["name"], r["features"].replace(" ", ","), r["scenario"], "|" + r["message"] + "|")
PY
while IFS= read -r line; do
    kind=${line%% *}; rest=${line#* }
    name=${rest%% *}; rest=${rest#* }
    f=${rest%% *}; rest=${rest#* }
    reason=${rest%% *}; rest=${rest#* }
    got=${rest#|}; got=${got%|}
    if [ "$kind" = t0 ]; then
        if out=$(t0 "$(elf "$f")" "$LOGS/$name.json"); then fail "$name accepted: $out"; fi
        case "$out" in *" $reason "*"$got"*) ;; *) fail "$name rejected for the wrong reason: $out" ;; esac
    else
        if out=$(python3 tools/diag.py "$reason" "$(elf "$f")" --log "$LOGS/$name.txt" 2>&1); then fail "$name accepted"; fi
        case "$out" in *"$got"*) ;; *) fail "$name rejected for the wrong reason: $out" ;; esac
    fi
    echo "$name rejected: $out"
done < build/negs.txt

echo "== public signature enforcement and refusal controls"
sh "$root/integration/signatures/guest.sh"

if [ -z "${C06_SKIP_RAW:-}" ]; then
    echo "== previous gate: integration/raw (B06) unchanged"
    "$root/integration/raw/check.sh" > "$LOGS/raw.txt" 2>&1 || { tail -20 "$LOGS/raw.txt" >&2; fail "integration/raw"; }
    tail -1 "$LOGS/raw.txt"
fi

echo "CHECK PASS: C06"
