#!/bin/bash
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
cd "$here/../.."
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
extract() { git archive "$@" | tar -x -C "$tmp"; }
extract b4dae4d50a2b45aaabbb84ebc4e250ca697287ef
extract 49a6036bf38cb617cd753d7ba3ebcb1deced2ed5 kernel/codesign/src kernel/codesign/Cargo.toml
extract 21916a605717fc477ff1094ed88f569c9c851bc4 integration/signatures
cd "$tmp"
git apply "$here/enforce.patch"
cargo test --offline --manifest-path runtime/linker/Cargo.toml
sh integration/signatures/build.sh "$tmp/images"
sed -i 's/-pagezero_size/-headerpad 0x4000 -pagezero_size/' integration/dynamic/fixtures/build.sh
sh integration/signatures/build.sh "$tmp/wide"
cp wide/c06prog.signed images/c06prog.wide
python3 -I integration/dynamic/tools/malform.py images/libc06.dylib images/libc06-badfixup.dylib
python3 -I "$here/run.py"
