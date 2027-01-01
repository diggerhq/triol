#!/usr/bin/env bash
# B08 check: host tests, object and C-API inspection, and (with --qemu) the
# QEMU harness runs: positive transcript plus two negative controls.
# Usage: kernel/fpsimd/check.sh [--qemu]   (from anywhere; needs rustup 1.90.0
# with aarch64-unknown-none-softfloat and llvm-tools, clang + lld for the EL0
# C program and the C API check, qemu-system-aarch64 with virt-8.2 for --qemu)
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
cd "$here"
T=aarch64-unknown-none-softfloat
F="--offline --locked"
ELF=debug/tirol-fpsimd-qemu
BIN=$(rustc --print sysroot)/lib/rustlib/$(rustc -vV | sed -n 's/host: //p')/bin
fail() { echo "CHECK FAIL: $*" >&2; exit 1; }
mkdir -p build/logs

echo "== fmt"
cargo fmt --manifest-path Cargo.toml -- --check
cargo fmt --manifest-path qemu/Cargo.toml -- --check

echo "== host tests"
cargo test $F --lib --target-dir build/host

echo "== bare-metal object: symbols and layout"
cargo build $F --target $T --target-dir build/lib
python3 - "$BIN/llvm-nm" build/lib/$T/debug/libtirol_fpsimd.rlib vectors/b08-v0.json <<'PY'
import json, subprocess, sys
nm, rlib, vec = sys.argv[1:]
v = json.load(open(vec))
syms = {}
for line in subprocess.run([nm, rlib], capture_output=True, text=True, check=True).stdout.splitlines():
    p = line.split()
    if len(p) == 3 and p[2].startswith("tirol_fpsimd_"):
        syms[p[2]] = (p[1], int(p[0], 16))
bad = 0
for k, w in (("off_fpcr", v["layout"]["off_fpcr"]), ("off_fpsr", v["layout"]["off_fpsr"]), ("state_size", v["layout"]["size"])):
    got = syms.get("tirol_fpsimd_" + k)
    ok = got == ("A", w)
    print(f"{k:10} object={got[1] if got else None} vector={w} {'OK' if ok else 'BAD'}"); bad += not ok
for s in v["symbols"]:
    ok = syms.get(s, ("?",))[0] == "T"
    print(f"global {s}: {'OK' if ok else 'MISSING'}"); bad += not ok
sys.exit(1 if bad else 0)
PY

echo "== C API: fpsimd.S assembles standalone, header layout compiles"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
clang --target=aarch64-none-elf -c src/fpsimd.S -o "$tmp/fpsimd.o"
printf '#include "tirol_fpsimd.h"\nvoid k(struct tirol_fp_state *s) { tirol_fpsimd_enable_el0(); tirol_fpsimd_save(s); tirol_fpsimd_restore(s); }\n' > "$tmp/use.c"
clang --target=aarch64-none-elf -ffreestanding -Iinclude -Wall -Werror -c "$tmp/use.c" -o "$tmp/use.o"
"$BIN/llvm-nm" "$tmp/fpsimd.o" | grep -q " T tirol_fpsimd_restore" || fail "C object lacks tirol_fpsimd_restore"
echo "C API: OK"

if [ "${1:-}" = "--qemu" ]; then
    echo "== vector file agrees with expect/pass.txt"
    python3 - vectors/b08-v0.json qemu/expect/pass.txt <<'PY'
import json, sys
v = json.load(open(sys.argv[1])); lines = open(sys.argv[2]).read().splitlines()
for c in v["cases"]:
    hit = [l for l in lines if l.startswith(f"FPQ CASE {c['name']} ")]
    assert hit == [f"FPQ CASE {c['name']} {c['expect']}"], (c["name"], hit)
    for l in c["lines"]:
        assert l in lines, (c["name"], l)
print(f"{len(v['cases'])} cases consistent")
PY
    echo "== QEMU: positive run"
    cargo build $F --manifest-path qemu/Cargo.toml --target $T --target-dir build/pass
    python3 qemu/run.py build/pass/$T/$ELF --expect qemu/expect/pass.txt --log build/logs/pass.txt >/dev/null
    echo "qemu pass: transcript matches qemu/expect/pass.txt"

    echo "== QEMU: negative controls (each must be rejected, with its own signature)"
    for n in $(python3 -c 'import json; print(" ".join(x["feature"] for x in json.load(open("vectors/b08-v0.json"))["negatives"]))'); do
        cargo build $F --manifest-path qemu/Cargo.toml --target $T --target-dir "build/$n" --features "$n"
        if python3 qemu/run.py "build/$n/$T/$ELF" --expect qemu/expect/pass.txt --log "build/logs/$n.txt" >/dev/null 2>&1; then
            fail "negative $n passed as good"
        fi
        python3 - "$n" "build/logs/$n.txt" vectors/b08-v0.json <<'PY'
import json, sys
n, log, vec = sys.argv[1:]
neg = next(x for x in json.load(open(vec))["negatives"] if x["feature"] == n)
text = open(log).read().splitlines()
missing = [s for s in neg["signature"] if s not in text]
if missing or "FPQ END" not in text:
    sys.exit(f"negative {n}: rejected but signature missing: {missing or 'FPQ END'}")
print(f"negative {n}: rejected with signature {neg['signature']}")
PY
    done
fi
echo "CHECK PASS"
