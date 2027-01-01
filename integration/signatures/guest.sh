#!/bin/sh
# SPDX-License-Identifier: Apache-2.0
set -eu
cd "$(dirname "$0")/../.."
tmp=$(mktemp -d)
tmp=$(cd "$tmp" && pwd)
export CARGO_TARGET_DIR="$tmp/target"
trap 'rm -rf "$tmp"' EXIT
export TIROL_C06_FIXTURES="$tmp/images"
C06_CSOPS=1 sh integration/signatures/build.sh "$TIROL_C06_FIXTURES"
cd "$TIROL_C06_FIXTURES"
python3 -I "$OLDPWD/integration/dynamic/tools/malform.py" libc06.dylib libc06-badfixup.dylib
cp c06prog.signed c06prog
cd "$OLDPWD"
cargo test --manifest-path runtime/linker/Cargo.toml --locked --offline --test load \
    signed_plan_omission -- --ignored --exact > "$tmp/plan.log" || {
  cat "$tmp/plan.log"
  exit 1
}
cat "$tmp/plan.log"
# Cargo also exits successfully when the name filter selects no test.
grep -Fxq 'test signed_plan_omission ... ok' "$tmp/plan.log" || {
  echo 'Missing signed plan omission check' >&2
  exit 1
}
for pair in signature-fixture:0 signature-bad-a:1 signature-bad-b:3; do
  cargo build --manifest-path integration/dynamic/kernel/Cargo.toml --locked --offline \
    --features "${pair%:*}" --target aarch64-unknown-none-softfloat
  python3 -I integration/signatures/guest.py "$tmp" "${pair#*:}"
done
for case in enforce-main tampered malformed duplicate outside xml der unmarked unknown default linker runtime; do
  case "$case" in
    linker|runtime)
      features=enforce-main
      cp "$TIROL_C06_FIXTURES/c06prog.$case" "$TIROL_C06_FIXTURES/c06prog"
      ;;
    default) features="" ;;
    enforce-main) features=enforce-main ;;
    *)
      features=signature-refusal
      cp "$TIROL_C06_FIXTURES/c06prog.$case" "$TIROL_C06_FIXTURES/refusal"
      ;;
  esac
  cargo build --manifest-path integration/dynamic/kernel/Cargo.toml --locked --offline \
    --features "$features" --target aarch64-unknown-none-softfloat
  python3 -I integration/signatures/guest.py "$tmp" "$case"
done
