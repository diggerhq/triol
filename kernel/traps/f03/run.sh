#!/usr/bin/env bash
# A07-1 evidence: F03's QEMU harness (kernel/threads) run on A07's real
# vectors and EL0 IRQ hook instead of kernel/threads/stubs/vectors.S.
#
# Works on a temporary copy of kernel/ with f03/threads-qemu.patch applied
# (the swap F03's owner takes over; this tree never edits kernel/threads).
#   1. the patched harness links A07's vector table and not the stub;
#   2. F03's own `check.sh --qemu` passes unchanged in that copy (10 wall-clock
#      runs, 1 icount run, F03's 3 negatives, 8 planted bugs);
#   3. A07-1 negatives: tirol-traps built with `break-irq-hook` (hook never
#      called) or `break-irq-frame` (hook's frame replacement dropped before
#      eret) must fail F03's transcript, first in the `preserve` case.
# Usage: kernel/traps/f03/run.sh [--no-f03-check]   (needs what check.sh --qemu needs)
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
kernel=$(cd "$here/../.." && pwd)
T=aarch64-unknown-none-softfloat
fail() { echo "A07-1 F03 FAIL: $*" >&2; exit 1; }

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
mkdir "$tmp/kernel"
(cd "$kernel" && tar --exclude=target --exclude=build -cf - .) | (cd "$tmp/kernel" && tar -xf -)
(cd "$tmp/kernel" && git apply -p2 "$here/threads-qemu.patch")
q="$tmp/kernel/threads/qemu"
grep -q 'stubs/vectors.S' "$q/src/main.rs" && fail "patched harness still includes the stub"

build() {  # target subdir, optional feature
    (cd "$q" && CARGO_TARGET_DIR=target/$1 cargo build -q --offline --locked --target $T ${2:+--features $2})
    echo "$q/target/$1/$T/debug/tirol-threads-qemu"
}

echo "== patched F03 harness links A07's vectors"
elf=$(build pass)
syms=$(llvm-nm "$elf" 2>/dev/null || "$(rustc --print sysroot)"/lib/rustlib/*/bin/llvm-nm "$elf")
grep -q ' T tirol_trap_vectors$' <<<"$syms" || fail "tirol_trap_vectors not linked"
grep -qE ' f03_vectors$| f03_launch$' <<<"$syms" && fail "stub vectors linked"
echo "tirol_trap_vectors linked, f03_vectors/f03_launch absent"

if [ "${1:-}" != "--no-f03-check" ]; then
    echo "== F03 check.sh --qemu on A07 vectors"
    CARGO_TARGET_DIR="$tmp/threads-target" "$tmp/kernel/threads/check.sh" --qemu
fi

want="$q/expect/pass.txt"
echo "== A07-1 positive under -icount (deterministic): F03's pass transcript on A07 vectors"
python3 -I "$q/run.py" "$elf" --expect "$want" --icount --timeout 60 >"$tmp/pass-icount.txt" 2>&1 ||
    { cat "$tmp/pass-icount.txt"; fail "patched harness does not match pass.txt under -icount"; }
echo "icount pass: transcript matches pass.txt"

echo "== A07-1 negatives under -icount (must fail F03's transcript in preserve)"
for f in break-irq-hook break-irq-frame; do
    elf=$(build "a07-$f" "a07-$f")
    if python3 -I "$q/run.py" "$elf" --expect "$want" --icount --timeout 60 >"$tmp/$f.txt" 2>&1; then
        fail "negative $f: transcript matched pass.txt"
    fi
    # First difference must be in the preserve case: lines 1-2 of pass.txt
    # match, lines 3-4 (preserve's CASE and CHECK) do not.
    lines=$(grep '^F03Q' "$tmp/$f.txt" | grep -v '^F03Q STAT' || true)
    [ "$(sed -n 1,2p "$want")" = "$(sed -n 1,2p <<<"$lines")" ] ||
        fail "negative $f: diverged before preserve"
    [ "$(sed -n 3,4p "$want")" != "$(sed -n 3,4p <<<"$lines")" ] ||
        fail "negative $f: preserve passed"
    got=$(sed -n 3,4p <<<"$lines" | tr '\n' ' ')
    echo "negative $f: caught in preserve (${got:-no CASE line: preserve never finished})"
done
echo "A07-1 F03 PASS"
