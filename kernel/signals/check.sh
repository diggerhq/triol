#!/bin/sh
# K03 check: format, lint, host tests, ABI facts (and their negative), the planted
# si_addr negative, planted-bug mutants and the bare-metal build. Run from anywhere.
# `--qemu` also boots the EL0 guest (needs python3 and qemu-system-aarch64; links with
# rust-lld), grades it against reference/mac-el0.txt, and requires the planted si_addr
# guest to fail both the transcript and the profile.
set -eu
cd "$(dirname "$0")"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$PWD/target}"
cargo fmt -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
# Negative control: a handler that gets the wrong si_addr must fail the host test.
if cargo test --locked --features planted-si-addr --test signals fault_frame >/dev/null 2>&1; then
  echo "negative: planted si_addr passed the host test"; exit 1
fi
echo "negative host: planted si_addr rejected"
python3 -I tools/facts.py
mkdir -p build
sed 's/^pub const SYS_SIGRETURN: u64 = 184;/pub const SYS_SIGRETURN: u64 = 185;/' src/abi.rs >build/abi_bad.rs
if python3 -I tools/facts.py build/abi_bad.rs >/dev/null; then
  echo "negative facts: altered sigreturn number passed"; exit 1
fi
echo "negative facts: altered sigreturn number rejected"
python3 -I -c 'import json,sys; d=json.load(open(sys.argv[1])); r=[l for l in open(sys.argv[2]).read().splitlines() if l and not l.startswith("#")]; assert d["v"]==0 and d["el0"]==r; print("v0.json:", len(r), "EL0 observations, equal to the reference profile")' vectors/v0.json reference/mac-el0.txt
cargo build --locked --target aarch64-unknown-none-softfloat
python3 mutants.py
if [ "${1:-}" = "--qemu" ]; then
  T=aarch64-unknown-none-softfloat
  cargo fmt --manifest-path qemu/Cargo.toml -- --check
  # Debug on purpose: tirol-traps' inline asm does not assemble in release (same as B06).
  cargo build --locked --manifest-path qemu/Cargo.toml --target $T --target-dir build/qemu
  cargo build --locked --manifest-path qemu/Cargo.toml --target $T --target-dir build/qemu-planted \
    --features planted-si-addr
  mkdir -p build/logs
  K=build/qemu/$T/debug/tirol-signals-qemu
  python3 qemu/run.py $K --expect qemu/expect/pass.txt --log build/logs/pass.txt >build/logs/pass.out
  python3 tools/profile.py build/logs/pass.out
  # Negative control: the guest whose kernel reports a wrong si_addr.
  P=build/qemu-planted/$T/debug/tirol-signals-qemu
  if python3 qemu/run.py $P --expect qemu/expect/pass.txt --log build/logs/planted.txt >build/logs/planted.out 2>&1; then
    echo "negative qemu: planted si_addr matched the transcript"; exit 1
  fi
  if python3 tools/profile.py build/logs/planted.out; then
    echo "negative qemu: planted si_addr passed the reference profile"; exit 1
  fi
  echo "qemu: transcript and profile pass; planted si_addr rejected by both"
fi
echo "K03 check: pass"
