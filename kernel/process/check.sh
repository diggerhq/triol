#!/bin/sh
# F06 check: format, lint, host tests (lifecycle, real B05/F03 tasks, case vector replay),
# the bare-metal build, the Linux host model against the vector's linux column, and the
# mutation controls. Run from anywhere.
set -eu
cd "$(dirname "$0")"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-target}"
cargo fmt -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo build --locked --target aarch64-unknown-none-softfloat
if [ "$(uname -s)" = Linux ]; then
  out="$CARGO_TARGET_DIR/host_model.out"
  python3 -I tools/host_model.py > "$out"
  grep -v '^#' vectors/cases.tsv | cut -f1,3 | diff - "$out"
  echo "host model: $(wc -l < "$out") cases match the linux column"
else
  echo "host model: skipped (not Linux; the linux column is the Linux builder's)"
fi
python3 -I mutants.py
echo "F06 check: pass"
