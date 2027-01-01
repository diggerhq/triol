#!/usr/bin/env bash
# L01 check: thread-local variables (runtime/tlv). Exit 0 = pass. Run from anywhere.
# 1. ttlv planner: fmt, unit tests on synthetic Mach-O fixtures, no_std build.
# 2. The untouched jq-1.8.2-macos-arm64 (fetched outside Git by research/targets/acquire.sh,
#    sha256-pinned) must plan ok: one descriptor bound to __tlv_bootstrap, 4-byte template.
# 3. The guest runtime builds as Mach-O (arm64-apple-macos12) and as ELF.
# 4. QEMU: four preempted EL0 threads made by K01's bsdthread_create over F03 (k01/),
#    jq's own descriptor, destructors, teardown, T0 UNSUPPORTED stops;
#    transcript must equal vectors/v0.txt. Negative control (two threads sharing one TLV
#    block) must be caught in that run, and every mutant in tools/qemu.py must fail it.
# Needs: cargo (repo toolchain), python3, curl, clang + ld.lld (LLVM 19 and 21 tested),
# qemu-system-aarch64. TIROL_TLV_JQ=path uses an already fetched jq.
set -euo pipefail
cd "$(dirname "$0")"
cargo fmt --check
(cd k01 && cargo fmt --check)
cargo test --locked -q
cargo check --locked -q --lib --target aarch64-unknown-none-softfloat
echo "PASS no_std planner builds for aarch64-unknown-none-softfloat"
cargo build --locked -q --bin ttlv
mkdir -p build
jq=${TIROL_TLV_JQ:-}
if [ -z "$jq" ]; then
  jq=$(../../research/targets/acquire.sh jq-1.8.2-macos-arm64 "$PWD/build/jq")
fi
out=$(target/debug/ttlv "$jq" --blob build/jq.tlvb)
echo "$out"
python3 -I - "$out" <<'P'
import json, sys
p = json.loads(sys.argv[1])
assert p["status"] == "ok" and p["flag"], p
assert p["template"] == {"vmaddr": "0x1000c4ae0", "size": "0x4", "init_size": "0x0", "align_log2": 2}, p
d = p["descriptors"]
assert len(d) == 1 and d[0]["offset"] == "0x0", d
assert d[0]["thunk"] == {"bind": "__tlv_bootstrap", "dylib": "/usr/lib/libSystem.B.dylib", "addend": 0}, d
print("PASS jq plan: 1 descriptor bound to __tlv_bootstrap, 4-byte zerofill template")
P
for t in arm64-apple-macos12 aarch64-none-elf; do
  clang --target=$t -O2 -ffreestanding -fno-builtin -mgeneral-regs-only -ffixed-x18 \
    -mno-outline-atomics -Wall -Wextra -Werror -Wno-unused-command-line-argument -c guest/tlv.c -o build/tlv-$t.o
  clang --target=$t -Iguest -c guest/tlv_thunk.S -o build/tlv_thunk-$t.o
done
echo "PASS guest runtime builds as Mach-O and ELF"
python3 -I tools/qemu.py build/jq.tlvb
echo "PASS L01"
