#!/usr/bin/env bash
# B03 check: stub MMU host tests, harness builds, real QEMU runs and negatives.
# Usage: integration/el0/check.sh   (from anywhere; needs rustup 1.90.0 with
# the aarch64-unknown-none-softfloat target, python3 and qemu-system-aarch64
# with the virt-8.2 machine). Logs land in integration/el0/build/logs/.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
cd "$here"
T=aarch64-unknown-none-softfloat
F="--offline --locked"
ELF=debug/tirol-el0-harness
LOGS=build/logs
fail() { echo "CHECK FAIL: $*" >&2; exit 1; }
mkdir -p "$LOGS"

echo "== fmt"
cargo fmt --manifest-path stubs/mmu/Cargo.toml -- --check
cargo fmt --manifest-path harness/Cargo.toml -- --check

echo "== stub MMU host tests (B01 stub)"
cargo test $F --manifest-path stubs/mmu/Cargo.toml --target-dir build/host

echo "== vector file matches the expected transcript"
python3 - vectors/b03-v0.json harness/expect/pass.txt harness/expect/a53-granule.txt <<'PY'
import json, sys
v = json.load(open(sys.argv[1]))
assert v["v"] == 0 and v["ticket"] == "B03"
for key, path in (("pass", sys.argv[2]), ("a53_granule", sys.argv[3])):
    want = "".join(l + "\n" for l in v["transcripts"][key])
    if open(path).read() != want:
        sys.exit(f"vectors/b03-v0.json transcripts.{key} != {path}")
lines = v["transcripts"]["pass"]
for c in v["cases"]:
    hit = [l for l in lines if l.startswith(f"EL0Q CASE {c['name']} ")]
    if len(hit) != 1 or c["expect"] not in hit[0]:
        sys.exit(f"case {c['name']}: expected '{c['expect']}' in {hit}")
    if c.get("relaunch") and f"EL0Q RELAUNCH {c['name']} Ok(Exit(37))" not in lines:
        sys.exit(f"case {c['name']}: no clean relaunch after the fault")
print(f"{len(v['cases'])} cases and {len(v['negatives'])} negatives consistent")
PY

echo "== bare-metal builds"
build() {  # variant [features]
    cargo build $F --manifest-path harness/Cargo.toml --target $T --target-dir "build/$1" ${2:+--features $2}
}
build pass
for n in neg-map-guard neg-exec-stack neg-kernel-uxn neg-early-abort; do build "$n" "$n"; done

echo "== QEMU: positive run"
python3 harness/run.py "build/pass/$T/$ELF" --expect harness/expect/pass.txt --log "$LOGS/pass.txt" >/dev/null
echo "qemu pass: transcript matches harness/expect/pass.txt"

echo "== QEMU: negative controls (each must be rejected, with its own signature)"
python3 harness/run.py "build/pass/$T/$ELF" --cpu cortex-a53 --expect harness/expect/a53-granule.txt --log "$LOGS/a53-granule.txt" >/dev/null
if python3 harness/run.py "build/pass/$T/$ELF" --cpu cortex-a53 --expect harness/expect/pass.txt >/dev/null 2>&1; then
    fail "cortex-a53 (no 16 KiB granule) passed as good"
fi
echo "negative cortex-a53: FAIL GRANULE, rejected against pass.txt"
python3 - "$T" "$ELF" "$LOGS" vectors/b03-v0.json <<'PY'
import json, subprocess, sys
t, elf, logs, vec = sys.argv[1:]
bad = 0
for n in json.load(open(vec))["negatives"]:
    log = f"{logs}/{n['feature']}.txt"
    r = subprocess.run([sys.executable, "harness/run.py", f"build/{n['feature']}/{t}/{elf}",
                        "--expect", "harness/expect/pass.txt", "--log", log],
                       capture_output=True, text=True)
    text = open(log).read()
    ok = r.returncode != 0 and all(s in text for s in n["signature"])
    print(f"negative {n['feature']}: exit={r.returncode} {'rejected with signature' if ok else 'NOT REJECTED AS EXPECTED'}")
    if not ok:
        sys.stderr.write(r.stderr)
        bad += 1
sys.exit(1 if bad else 0)
PY
echo "CHECK PASS"
