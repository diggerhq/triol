#!/bin/sh
# F02 check: format, lint, host tests, negative controls, bare-metal build.
# `--qemu` also boots the guest probe (needs python3 and qemu-system-aarch64; links with rust-lld).
set -eu
cd "$(dirname "$0")"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-target}"
cargo fmt -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo build --locked --target aarch64-unknown-none-softfloat
python3 mutants.py
if [ "${1:-}" = "--qemu" ]; then
  T=aarch64-unknown-none-softfloat
  cargo fmt --manifest-path qemu/Cargo.toml -- --check
  cargo build --locked --manifest-path qemu/Cargo.toml --target $T --target-dir build/qemu
  K=build/qemu/$T/debug/tirol-vmapi-qemu
  V=virtualization=off,secure=off,gic-version=3
  python3 qemu/run.py $K --expect qemu/expect/pass.txt --log build/logs/pass.txt >/dev/null
  # Values are measured: two CPUs and a 1 GHz counter must change the answers.
  python3 qemu/run.py $K --smp 2 --expect qemu/expect/smp2.txt --log build/logs/smp2.txt >/dev/null
  TIROL_MACHINE=virt-10.0,$V python3 qemu/run.py $K --expect qemu/expect/virt10.txt --log build/logs/virt10.txt >/dev/null
  # Negative: a CPU without the 16 KiB granule is refused, not reported as 16 KiB.
  python3 qemu/run.py $K --cpu cortex-a53 --expect qemu/expect/a53.txt --log build/logs/a53.txt >/dev/null
  # Negative control on the comparison itself: the a53 transcript must not pass as max.
  if python3 qemu/run.py $K --cpu cortex-a53 --expect qemu/expect/pass.txt >/dev/null 2>&1; then
    echo "negative qemu: a53 run matched pass.txt"; exit 1
  fi
  echo "qemu: 4 transcripts match qemu/expect/, a53 rejected against pass.txt"
fi
echo "F02 check: pass"
