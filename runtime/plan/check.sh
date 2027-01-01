#!/usr/bin/env bash
# A12 link-plan check. Run from anywhere: runtime/plan/check.sh
# Needs: cargo (rust >= 1.85), python3, llvm-objdump (set TIROL_PLAN_NO_LLVM=1 to report the
# LLVM cross-check as SKIPPED instead of failing), rustup target aarch64-unknown-none-softfloat
# for the no_std build (set TIROL_PLAN_NO_NOSTD=1 to report it SKIPPED), and curl for the jq
# 1.8.2 release binary fetched by research/targets/acquire.sh into target/jq (set JQ to a copy
# already on disk, or TIROL_PLAN_NO_JQ=1 to report the jq case SKIPPED).
set -euo pipefail
cd "$(dirname "$0")"
cargo fmt --check
cargo test --locked -q
if rustup target list --installed 2>/dev/null | grep -qx aarch64-unknown-none-softfloat; then
  cargo check --locked -q --lib --target aarch64-unknown-none-softfloat
  echo "PASS no_std library builds for aarch64-unknown-none-softfloat"
elif [ "${TIROL_PLAN_NO_NOSTD:-}" = 1 ]; then
  echo "SKIPPED no_std build (TIROL_PLAN_NO_NOSTD=1)"
else
  echo "FAIL aarch64-unknown-none-softfloat target not installed (rustup target add aarch64-unknown-none-softfloat)"; exit 1
fi
cargo build --locked -q --bin tplan
if [ -z "${JQ:-}" ] && [ "${TIROL_PLAN_NO_JQ:-}" != 1 ]; then
  JQ=$(sh ../../research/targets/acquire.sh jq-1.8.2-macos-arm64 "$PWD/target/jq") || {
    echo "FAIL could not fetch jq 1.8.2 (set JQ=path or TIROL_PLAN_NO_JQ=1)"; exit 1; }
  export JQ
fi
python3 -I check.py

# Negative controls: planners with a deliberate TLV bug must fail check.py.
mutant() { # name, exact line in src/tlv.rs, replacement
  local d="target/mutants/$1"
  rm -rf "$d"; mkdir -p "$d"
  cp -R Cargo.toml Cargo.lock src "$d/"
  python3 -I - "$d/src/tlv.rs" "$2" "$3" <<'PY'
import sys
p, old, new = sys.argv[1:]
s = open(p).read()
if s.count(old) != 1:
    sys.exit("mutant anchor not found once: " + old)
open(p, "w").write(s.replace(old, new))
PY
  (cd "$d" && CARGO_TARGET_DIR="$PWD/../../mutants-build" cargo build --locked -q --bin tplan)
  if TPLAN="$PWD/target/mutants-build/debug/tplan" python3 -I check.py >"$d.log" 2>&1; then
    echo "FAIL mutant $1 passed check.py"; exit 1
  fi
  echo "PASS mutant $1 fails check.py ($(grep -c '^FAIL' "$d.log") failures)"
}
mutant drop_descriptor '    descriptors.sort_by_key(|d| d.addr);' \
  '    descriptors.sort_by_key(|d| d.addr); descriptors.pop();'
mutant total_size_off '            total_size: end - start,' '            total_size: end - start + 8,'
mutant init_size_whole '            init_size: init_end - start,' '            init_size: end - start,'
echo "A12 check.sh: PASS"
