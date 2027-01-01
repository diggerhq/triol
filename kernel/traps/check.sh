#!/usr/bin/env bash
# A07 check: host tests, bare-metal offsets/probe inspection, assembler
# negative controls and (with --qemu) the three QEMU probe runs.
# Usage: kernel/traps/check.sh [--qemu]   (from anywhere; needs rustup 1.90.0,
# llvm-tools for the inspection step and qemu-system-aarch64 for --qemu)
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
cd "$here"
T=aarch64-unknown-none-softfloat
F="--offline --locked"
BIN=$(rustc --print sysroot)/lib/rustlib/$(rustc -vV | sed -n 's/host: //p')/bin
fail() { echo "CHECK FAIL: $*" >&2; exit 1; }

echo "== fmt"
cargo fmt --manifest-path Cargo.toml -- --check
cargo fmt --manifest-path qemu/Cargo.toml -- --check

echo "== host tests"
cargo test $F --lib --target-dir build/host

echo "== bare-metal object"
cargo build $F --target $T --target-dir build/lib
# Optimised builds must assemble too (B03/B06 link A07 into release kernels).
cargo build $F --release --target $T --target-dir build/lib
rlib=build/lib/$T/debug/libtirol_traps.rlib
python3 - "$BIN/llvm-nm" "$BIN/llvm-objdump" "$rlib" vectors/a07-v0.json <<'PY'
import json, re, subprocess, sys
nm, objdump, rlib, vec = sys.argv[1:]
v = json.load(open(vec))
lay = v["layout"]
syms = {}
for line in subprocess.run([nm, rlib], capture_output=True, text=True, check=True).stdout.splitlines():
    parts = line.split()
    if len(parts) == 3 and parts[2].startswith("tirol_"):
        syms[parts[2]] = (parts[1], int(parts[0], 16))
want = {"ctx_size": lay["ctx_size"], "sp_el0": lay["off_sp_el0"], "elr_el1": lay["off_elr_el1"],
        "spsr_el1": lay["off_spsr_el1"], "esr_el1": lay["off_esr_el1"], "far_el1": lay["off_far_el1"],
        "vector": lay["off_vector"]}
bad = 0
for k, w in want.items():
    got = syms.get("tirol_trap_off_" + k)
    ok = got is not None and got[0] == "A" and got[1] == w
    print(f"offset {k:9} object={got[1] if got else None} vector={w} {'OK' if ok else 'BAD'}")
    bad += not ok
for s in ["tirol_trap_vectors", "tirol_enter_user", "tirol_trap_dispatch", "tirol_el0_probe"]:
    if s not in syms or syms[s][0] != "T":
        print("missing global", s); bad += 1
dis = subprocess.run([objdump, "-d", "--section=.text.tirol_el0_probe", rlib], capture_output=True, text=True, check=True).stdout
words = re.findall(r"^\s+[0-9a-f]+:\s+([0-9a-f]{8})\s", dis, re.M)
ok = words == v["probe"]["probe_words"]
print("probe words assembled =", "published" if ok else f"DIFFER {words}")
bad += not ok
dis = subprocess.run([objdump, "-d", "--section=.text.tirol_traps", rlib], capture_output=True, text=True, check=True).stdout
starts = re.findall(r"^\s+([0-9a-f]+):\s+d104c3ff\s+sub\s+sp, sp, #0x130", dis, re.M)
ok = [int(s, 16) for s in starts] == [i * 0x80 for i in range(16)]
print("vector slots at 0x80 strides, each 'sub sp, sp, #0x130':", "OK" if ok else f"BAD {starts}")
bad += not ok
sys.exit(1 if bad else 0)
PY

echo "== negative: assembler must reject layout drift and slot overflow"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
neg() {  # name, sed expression applied to a copy of src/entry.S
    rm -rf "$tmp/c" && mkdir "$tmp/c" && cp -r Cargo.toml Cargo.lock src vectors "$tmp/c/"
    sed -i "$2" "$tmp/c/src/entry.S"
    cmp -s src/entry.S "$tmp/c/src/entry.S" && fail "negative $1 did not change the source"
    if cargo build $F --target $T --manifest-path "$tmp/c/Cargo.toml" --target-dir build/neg >"$tmp/$1.log" 2>&1; then
        fail "negative $1 assembled"
    fi
    grep -qE "$3" "$tmp/$1.log" || { cat "$tmp/$1.log"; fail "negative $1: wrong error"; }
    echo "negative $1: rejected ($3)"
}
neg sp_el0_literal 's/TT_SP_EL0 != 248/TT_SP_EL0 != 256/' 'layout drifted from contract v0'
neg slot_overflow '0,/    b       tirol_trap_entry/s//    .rept 29\n    nop\n    .endr\n    b       tirol_trap_entry/' 'org|backwards|overlap'
neg probe_size 's/^    svc     #0x13$/    svc     #0x13\n    nop/' 'org|backwards|overlap'

if [ "${1:-}" = "--qemu" ]; then
    echo "== QEMU probe runs"
    mkdir -p build/logs
    for v in pass break-restore el1-svc; do
        opt=""; [ "$v" != pass ] && opt="--features $v"
        cargo build $F --manifest-path qemu/Cargo.toml --target $T --target-dir build/$v $opt
        python3 qemu/run.py build/$v/$T/debug/tirol-traps-qemu --expect qemu/expect/$v.txt --log build/logs/$v.txt
        echo "qemu $v: transcript matches qemu/expect/$v.txt"
    done
    # Comparator negative: the faulty break-restore kernel must not pass as good.
    if python3 qemu/run.py build/break-restore/$T/debug/tirol-traps-qemu --expect qemu/expect/pass.txt --log build/logs/neg-break-restore-vs-pass.txt >/dev/null 2>&1; then
        echo "FAIL: break-restore kernel matched pass.txt"; exit 1
    fi
    echo "negative qemu: break-restore kernel rejected against pass.txt"
fi
echo "CHECK PASS"
