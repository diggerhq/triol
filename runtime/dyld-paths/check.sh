#!/usr/bin/env bash
# L02-2 check: format, unit + vector + Mach-O tests, no_std build for the guest target, real
# clang/ld64.lld fixtures cross-checked with llvm-objdump, then the planted-bug negative control.
# Exit 0 = pass. Run from anywhere.
# Needs: rustup 1.90.0 with rustfmt and aarch64-unknown-none-softfloat, python3, clang,
# ld64.lld and llvm-objdump (LLVM 19 tested).
set -euo pipefail
cd "$(dirname "$0")"
here=$PWD
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

cargo fmt --check
python3 -I vectors/gen.py | cmp -s - vectors/v0.json || { echo "FAIL vectors/v0.json is stale: python3 -I vectors/gen.py > vectors/v0.json"; exit 1; }
cargo test --locked -q
cargo check --locked -q --lib --target aarch64-unknown-none-softfloat
cargo build --locked -q --bin dpaths

OUT="$tmp/fx" fixtures/build.sh
python3 -I check.py "$tmp/fx" "$here/target/debug/dpaths"

# Negative control: remove the compatibility-version condition. The vector suite must fail on
# compat_version_too_low and the too-old libv fixture must then load.
cp -r Cargo.toml Cargo.lock src tests vectors "$tmp/"
mkdir -p "$tmp/mutant" && mv "$tmp"/{Cargo.toml,Cargo.lock,src,tests,vectors} "$tmp/mutant/"
python3 -I - "$tmp/mutant/src/resolve.rs" <<'PY'
import sys
p = sys.argv[1]
s = open(p).read()
old = "// COMPAT-CHECK (check.sh's mutant removes this condition)\n            if provided < required {"
assert s.count(old) == 1, "mutant anchor not found"
open(p, "w").write(s.replace(old, "if false && provided < required {"))
PY
export CARGO_TARGET_DIR="$here/target/mutant"
if (cd "$tmp/mutant" && cargo test --locked -q --test vectors >"$tmp/mutant.log" 2>&1); then
  echo "FAIL mutant: vector suite passed without the compatibility check"; exit 1
fi
grep -q compat_version_too_low "$tmp/mutant.log" || { cat "$tmp/mutant.log"; echo "FAIL mutant: wrong failure"; exit 1; }
(cd "$tmp/mutant" && cargo build --locked -q --bin dpaths)
main=/Applications/Demo.app/Contents/MacOS/Demo
if "$CARGO_TARGET_DIR/debug/dpaths" --root "$tmp/fx/neg" --main "$main" | grep -q incompatible_library_version; then
  echo "FAIL mutant: neg fixture still rejected"; exit 1
fi
echo "PASS negative control: without the check, compat_version_too_low fails and the old libv loads"
echo "PASS L02-2 runtime/dyld-paths"
