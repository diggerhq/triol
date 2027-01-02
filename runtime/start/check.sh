#!/usr/bin/env bash
# C05 user-mode startup check. Run from anywhere: runtime/start/check.sh   (exit 0 = pass)
# Needs: cargo (repo pins 1.90.0) with target aarch64-unknown-none-softfloat, clang and
# ld64.lld (LLVM >= 18), qemu-system-aarch64, python3.
# Host tests cover the formats and the launch itself; tools/run.py boots the guest at EL0
# under QEMU (TCG, -cpu max) at two slide sets and checks the recorded vectors.
set -euo pipefail
cd "$(dirname "$0")"
cargo fmt --check
cargo test --locked -q
(cd mach-ready && cargo fmt --check && cargo test --locked -q && cargo build --locked -q --target aarch64-unknown-none-softfloat)
if rustup target list --installed 2>/dev/null | grep -qx aarch64-unknown-none-softfloat; then
  cargo check --locked -q --lib --target aarch64-unknown-none-softfloat
  echo "PASS no_std library builds for aarch64-unknown-none-softfloat"
else
  echo "FAIL aarch64-unknown-none-softfloat target not installed"; exit 1
fi
# B05 pre-integration (b05/): needs kernel/tasks, which is on worker/B05 (PR 33), not main.
if [ -f ../../kernel/tasks/Cargo.toml ]; then
  (cd b05 && cargo fmt --check && cargo test --locked -q)
  echo "PASS C05 -> B05 adapter"
else
  echo "NOT RUN C05 -> B05 adapter (kernel/tasks absent on this base; B05 is PR 33)"
fi
out="${C05_OUT:-target/c05-run}"
python3 -I tools/run.py --out "$out"
rustc --edition 2021 --test harness/arena.rs -o "$out/test-arena"
"$out/test-arena"
python3 -I tools/tlv.py "$out"
python3 -I tools/reexports.py "$out"
python3 -I tools/capacity.py "$out"
python3 -I tools/verified.py "$out"
python3 -I tools/unix.py "$out"
python3 -I tools/worker.py "$out"
python3 -I tools/display.py "$out"
python3 -I tools/display_input.py "$out"
