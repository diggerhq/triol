#!/bin/sh
# K07-1 check: format, lint, host tests (hand vectors in both formats, truncation and
# over-depth negatives, mutation sweep, pinned vectors/v0.json), planted-bug controls
# (mutants.py) and the bare-metal no_std build. Run from anywhere.
set -eu
cd "$(dirname "$0")"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$PWD/target}"
unset TIROL_WRITE_VECTOR
cargo fmt -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo build --locked --target aarch64-unknown-none-softfloat
python3 -I -c 'import json,sys
d=json.load(open(sys.argv[1]))
assert d["v"]==0 and d["vectors"] and d["negatives"]
assert all(v["status"]=="verified" for v in d["vectors"])
assert all(n["ioreturn"] in ("0xe00002c2","0xe00002c7") for n in d["negatives"])
assert all(p["status"]=="PENDING" for p in d["pending"])
print("v0.json:", len(d["vectors"]), "vectors,", len(d["negatives"]), "negatives,", len(d["pending"]), "PENDING Mac captures")' vectors/v0.json
python3 mutants.py
echo "K07-1 check: pass"
