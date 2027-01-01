#!/usr/bin/env bash
# B06 check: the first kernel demonstration. Builds the payloads and every kernel
# variant, runs them under QEMU with the T0 runner (fresh binary challenge per run),
# checks the diag evidence and requires every negative control to be rejected for
# its own reason. Needs rustup 1.90.0 with aarch64-unknown-none-softfloat, python3,
# qemu-system-aarch64 (virt-8.2) and LLVM (llvm-mc, llvm-objcopy, llvm-readobj).
# No payload is ever executed on the host. Logs land in integration/raw/build/logs/.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../.." && pwd)
cd "$here"
T=aarch64-unknown-none-softfloat
ELF=debug/tirol-raw
LOGS=build/logs
V=vectors/b06-v0.json
fail() { echo "CHECK FAIL: $*" >&2; exit 1; }
rm -rf "$LOGS"; mkdir -p "$LOGS"
export TIROL_PAYLOADS="$here/build/payloads"

echo "== fmt"
cargo fmt --manifest-path kernel/Cargo.toml -- --check
python3 -m py_compile tools/diag.py

echo "== payloads (A04 build script unchanged + B06 probe), pinned hashes"
OUT="$TIROL_PAYLOADS" sh payloads/build.sh > "$LOGS/payloads.sha256"
python3 - "$V" "$LOGS/payloads.sha256" <<'PY'
import json, sys
want = json.load(open(sys.argv[1]))["payloads"]
got = {l.split()[1].removesuffix(".macho"): l.split()[0] for l in open(sys.argv[2])}
if got != want:
    sys.exit(f"payload hashes {got} != pinned {want}")
print("payload hashes match vectors/b06-v0.json")
PY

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
elf() { local f=${1:--}; f=${f// /_}; echo "build/k/$f/$T/$ELF"; }
t0() {  # elf out expect-args...
    local e=$1 o=$2; shift 2
    (cd "$root" && python3 -m qa.runner.t0 qemu "integration/raw/$e" --input-addr 0x41000000 --out "integration/raw/$o" "$@")
}

echo "== QEMU: positive runs through the T0 runner"
python3 - "$V" <<'PY' > build/runs.txt
import json, sys
for r in json.load(open(sys.argv[1]))["runs"]:
    arg = f"--expect {r['expect']}" if "expect" in r else f"--expect-file integration/raw/{r['expect_file']}"
    for i in range(r["repeat"]):
        print(r["name"], i + 1, r["features"].replace(" ", "_") or "-", arg)
PY
while read -r name i f arg; do
    out=$(t0 "$(elf "$f")" "$LOGS/$name-$i.json" $arg) || fail "$name run $i: $out"
    echo "$name run $i: $out"
done < build/runs.txt
python3 - "$LOGS" <<'PY'
import json, sys
a, b = (json.load(open(f"{sys.argv[1]}/g1-{i}.json")) for i in (1, 2))
if a["challenge"] == b["challenge"] or a["profile"]["elf_sha256"] != b["profile"]["elf_sha256"]:
    sys.exit("g1 runs must use one ELF and two different challenges")
print(f"g1: same ELF, challenges {a['challenge']} and {b['challenge']}")
PY

echo "== QEMU: diag evidence (own driver; the T0 runner rejects these builds)"
python3 - "$V" <<'PY' > build/diag.txt
import json, sys
for r in json.load(open(sys.argv[1]))["diag"]:
    print(r["name"], r["features"].replace(" ", "_"))
PY
while read -r name f; do
    python3 tools/diag.py "$name" "$(elf "$f")" --log "$LOGS/diag-$name.txt" || fail "diag $name"
done < build/diag.txt

echo "== QEMU: negative controls (each must be rejected, with its own reason)"
python3 - "$V" <<'PY' > build/negs.txt
import json, sys
v = json.load(open(sys.argv[1]))
for r in v["negatives"]:
    arg = f"--expect {r['expect']}" if "expect" in r else f"--expect-file integration/raw/{r['expect_file']}"
    print("t0", r["name"], r["features"].replace(" ", "_"), r["reason"], "|" + r["got"] + "|", arg)
for r in v["diag_negatives"]:
    print("diag", r["name"], r["features"].replace(" ", "_"), r["scenario"], "|" + r["message"] + "|")
PY
while IFS= read -r line; do
    kind=${line%% *}; rest=${line#* }
    name=${rest%% *}; rest=${rest#* }
    f=${rest%% *}; rest=${rest#* }
    reason=${rest%% *}; rest=${rest#* }
    got=${rest#|}; got=${got%%|*}; arg=${rest##*|}
    if [ "$kind" = t0 ]; then
        if out=$(t0 "$(elf "$f")" "$LOGS/$name.json" $arg); then fail "$name accepted: $out"; fi
        case "$out" in *" $reason "*"$got"*) ;; *) fail "$name rejected for the wrong reason: $out" ;; esac
    else
        if out=$(python3 tools/diag.py "$reason" "$(elf "$f")" --log "$LOGS/$name.txt" 2>&1); then fail "$name accepted"; fi
        case "$out" in *"$got"*) ;; *) fail "$name rejected for the wrong reason: $out" ;; esac
    fi
    echo "$name rejected: $out"
done < build/negs.txt

echo "CHECK PASS: B06"
