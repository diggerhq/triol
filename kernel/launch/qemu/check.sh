#!/usr/bin/env bash
# F08-4 QEMU check: the initial thread's TSD (TPIDRRO_EL0) and EL0 counter access, seen
# from EL0 by a guest launched through kernel/launch. Builds the payloads (pinned hashes)
# and the kernel variants, runs the pass build twice through the T0 runner (fresh challenge
# each), then requires each negative control to be rejected with its own T0 line.
# Needs rustup 1.90.0 + aarch64-unknown-none-softfloat, python3, qemu-system-aarch64
# (virt-8.2) and LLVM (llvm-mc, llvm-objcopy, llvm-readobj). Logs: qemu/build/logs/.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../../.." && pwd)
cd "$here"
T=aarch64-unknown-none-softfloat
V=vectors/f08-4-v0.json
LOGS=build/logs
fail() { echo "QEMU FAIL: $*" >&2; exit 1; }
rm -rf "$LOGS"; mkdir -p "$LOGS"
export TIROL_PAYLOADS="$here/build/payloads"

cargo fmt -- --check
OUT="$TIROL_PAYLOADS" sh payloads/build.sh > "$LOGS/payloads.sha256"
python3 - "$V" "$LOGS/payloads.sha256" <<'PY'
import json, sys
want = json.load(open(sys.argv[1]))["payloads"]
got = {l.split()[1].removesuffix(".macho"): l.split()[0] for l in open(sys.argv[2])}
if got != want:
    sys.exit(f"payload hashes {got} != pinned {want}")
PY
echo "PASS payload hashes match $V"

elf() { echo "build/k/${1:-pass}/$T/debug/tirol-launch-qemu"; }
for f in pass neg-no-tsd neg-counter-trap; do
    feat=; [ "$f" = pass ] || feat="--features $f"
    cargo build --offline --locked --target $T --target-dir "build/k/$f" $feat \
        >/dev/null 2>"$LOGS/build-$f.txt" || { cat "$LOGS/build-$f.txt" >&2; fail "build $f"; }
done
cargo clippy --offline --locked --target $T --target-dir build/k/pass -q -- -D warnings
t0() {  # elf out
    (cd "$root" && python3 -m qa.runner.t0 qemu "kernel/launch/qemu/$1" --input-addr 0x41000000 \
        --out "kernel/launch/qemu/$2" --expect-file kernel/launch/qemu/expect/tsd.json)
}
for i in 1 2; do
    out=$(t0 "$(elf pass)" "$LOGS/pass-$i.json") || fail "pass run $i: $out"
    echo "PASS tsd_counter_el0 run $i: $out"
done
python3 - "$LOGS" <<'PY'
import json, sys
a, b = (json.load(open(f"{sys.argv[1]}/pass-{i}.json")) for i in (1, 2))
if a["challenge"] == b["challenge"] or a["profile"]["elf_sha256"] != b["profile"]["elf_sha256"]:
    sys.exit("pass runs must use one ELF and two different challenges")
PY
python3 - "$V" <<'PY' > build/negs.txt
import json, sys
for r in json.load(open(sys.argv[1]))["negatives"]:
    print(r["name"], r["reason"], r["got"], sep="|")
PY
while IFS='|' read -r name reason got; do
    if out=$(t0 "$(elf "$name")" "$LOGS/$name.json"); then fail "$name accepted: $out"; fi
    case "$out" in *" $reason "*"$got"*) ;; *) fail "$name rejected for the wrong reason: $out" ;; esac
    echo "PASS $name rejected: $out"
done < build/negs.txt
echo "PASS F08-4 QEMU"
