#!/bin/sh
# B04 check: build the A05 adapter, the A04 fixtures and two real dynamic executables into a
# scratch directory, then compare stated expectations, the B04 model, LLVM and A05.
# Needs: cargo (toolchain from rust-toolchain.toml), python3, LLVM 19 (llvm-mc, llvm-objdump,
# ld64.lld), GNU aarch64 binutils (for fixtures/static/build.sh).
# Env: OUT (default $TMPDIR/tirol-b04), SEEDS (default 20), PER_SEED (default 500),
# MUTATE=1 also runs the A05 mutation sweep (images/mutants.py).
set -eu
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../.." && pwd)
out=${OUT:-${TMPDIR:-/tmp}/tirol-b04}
mkdir -p "$out"
td="$out/target"
cargo build --locked --offline --quiet --manifest-path "$root/kernel/image/Cargo.toml" --example plan --target-dir "$td"
(cd "$root/fixtures/static" && OUT="$out/a04" ./build.sh)
"$here/dynamic/build.sh" "$out/dynamic"
cd "$root/qa"
python3 -m images.envelopes --check
python3 -m unittest -q images.test_images
python3 -m images.run --adapter "$td/debug/examples/plan" --fixtures "$out/a04" --dynamic "$out/dynamic" \
  --seeds "${SEEDS:-20}" --per-seed "${PER_SEED:-500}" --out "$out"
if [ -n "${MUTATE:-}" ]; then python3 -m images.mutants; fi
