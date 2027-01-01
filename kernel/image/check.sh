#!/bin/sh
# A05 self-contained check. Run from anywhere; build products go to $TARGET_DIR.
# Optional: A04_DIR=<dir with A04 *.macho outputs> also plans those artifacts.
# Optional: MUTATE=1 runs the mutation sweep (vectors/mutate.py) on a scratch copy.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
m="$here/Cargo.toml"
td=${TARGET_DIR:-${TMPDIR:-/tmp}/tirol-image-target}
cargo fmt --manifest-path "$m" -- --check
python3 "$here/vectors/gen.py" --check
cargo test --locked --offline --manifest-path "$m" --target-dir "$td"
cargo check --locked --offline --manifest-path "$m" --target aarch64-unknown-none-softfloat --target-dir "$td"
cargo build --locked --offline --manifest-path "$m" --example plan --target-dir "$td"
set --
if [ -n "${A04_DIR:-}" ]; then
  for f in "$A04_DIR"/*.macho; do [ -f "$f" ] && set -- "$@" "$f"; done
fi
python3 "$here/vectors/check_adapter.py" "$td/debug/examples/plan" "$@"
if [ -n "${MUTATE:-}" ]; then python3 "$here/vectors/mutate.py" "$td"; fi
echo "A05 check: pass"
