#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
set -euo pipefail
build=$(realpath "${1:?path to I02 build tree}")
cd "$(dirname "$0")"
export PATH=/usr/lib/llvm-19/bin:$PATH
for variant in no-start no-link; do
    cargo build --offline --locked --manifest-path "$variant/runtime/start/Cargo.toml" --bin tstart
done
python3 -I runtime/start/tools/run.py --out c05 | tee c05.log
python3 -I runtime/libsystem_kernel/tools/run.py --out l04 | tee l04.log
python3 -I measure.py "$build" | tee preflight.log
python3 -I boundary.py | tee boundary.log
sha256sum jq-macos-arm64 l04/libsystem_kernel.dylib c05/build/{dyld,kernel.elf} \
    {.,no-link,no-start}/runtime/start/target/debug/tstart probe/probe \
    c05.log l04.log boundary.log preflight.log probe/serial.txt isolated.log no-start/isolated.log images.sha256 results.tsv >SHA256SUMS
