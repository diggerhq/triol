#!/bin/sh
# K10 check: format, lint, host tests, bare-metal build, probe self-test.
# `--qemu` also boots the guest probe and grades each transcript with the independent
# layout probe (needs python3 and qemu-system-aarch64; links with rust-lld).
set -eu
cd "$(dirname "$0")"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-target}"
cargo fmt -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
# Negative control in the host tests too: the misplaced field breaks page_contents.
if cargo test --locked --features wrong-offset --test host page_contents >/dev/null 2>&1; then
  echo "negative host: wrong-offset build passed page_contents"; exit 1
fi
cargo build --locked --target aarch64-unknown-none-softfloat
python3 test_probe.py
if [ "${1:-}" = "--qemu" ]; then
  T=aarch64-unknown-none-softfloat
  Q="--locked --release --manifest-path qemu/Cargo.toml --target $T"
  cargo fmt --manifest-path qemu/Cargo.toml -- --check
  cargo clippy $Q --target-dir build/qemu -- -D warnings
  cargo build $Q --target-dir build/qemu
  cargo build $Q --target-dir build/qemu-wrong --features wrong-offset
  K=build/qemu/$T/release/tirol-commpage-qemu
  W=build/qemu-wrong/$T/release/tirol-commpage-qemu
  L=build/logs
  # Positive: the default CPU, and two CPUs without FEAT_RNG (entropy refused, not faked).
  python3 qemu/run.py $K --log $L/max.txt
  python3 probe.py $L/max.txt > $L/max.grade || { cat $L/max.grade; exit 1; }
  python3 qemu/run.py $K --cpu cortex-a76 --smp 2 --log $L/a76-smp2.txt
  python3 probe.py $L/a76-smp2.txt > $L/a76-smp2.grade || { cat $L/a76-smp2.grade; exit 1; }
  # No 16 KiB granule: refused before anything is mapped (probe exit 3), never a pass.
  python3 qemu/run.py $K --cpu cortex-a53 --log $L/a53.txt
  rc=0; python3 probe.py $L/a53.txt > $L/a53.grade || rc=$?
  [ $rc -eq 3 ] || { cat $L/a53.grade; echo "a53: expected refusal, probe rc=$rc"; exit 1; }
  # Negative control: ACTIVE_CPUS one byte late must be caught by the independent probe.
  python3 qemu/run.py $W --log $L/wrong-offset.txt
  rc=0; python3 probe.py $L/wrong-offset.txt > $L/wrong-offset.grade || rc=$?
  if [ $rc -ne 1 ] || ! grep -q "^GRADE fail rw_active_cpus " $L/wrong-offset.grade; then
    cat $L/wrong-offset.grade; echo "negative qemu: wrong-offset page not rejected"; exit 1
  fi
  echo "qemu: max and a76x2 pass, a53 refused, wrong-offset rejected at rw_active_cpus"
fi
echo "K10 check: pass"
