#!/usr/bin/env bash
# EC02 checks. Usage: drivers/nvme/check.sh [--no-qemu] [out-dir]   (from anywhere)
# Host: fmt, clippy (host and guest target), host tests against the model controller, the
# trust-completion negative control (must fail the rejection tests), guest build, W+X check.
# QEMU (default): six cases in check.py on QEMU virt-8.2 with -device nvme.
# Needs rustup 1.90.0 with aarch64-unknown-none-softfloat, clippy, rustfmt, readelf, python3,
# qemu-system-aarch64 listing virt-8.2; fsck.fat (dosfstools) is used when present.
set -euo pipefail
cd "$(dirname "$0")/../.."
QEMU_RUN=1
if [ "${1:-}" = "--no-qemu" ]; then QEMU_RUN=0; shift; fi
OUT=${1:-build/ec02-evidence}
T=aarch64-unknown-none-softfloat
M=drivers/nvme/Cargo.toml
F="--offline --locked"
mkdir -p "$OUT"

echo "== fmt"
cargo fmt --manifest-path $M -- --check
echo "== clippy"
cargo clippy $F --manifest-path $M --all-targets --target-dir build/ec02-host -- -D warnings
cargo clippy $F --manifest-path $M --release --target $T --target-dir build/ec02 -- -D warnings
echo "== host tests"
cargo test $F --manifest-path $M --target-dir build/ec02-host
# Integration tests link a normal library, including with every feature enabled.
cargo test $F --manifest-path $M --all-features --target-dir build/ec02-host
cargo build $F --manifest-path $M --all-features --release --target $T --target-dir build/ec02-all
# Plant the fault only in a disposable sibling so relative dependencies resolve.
mutant=$(mktemp -d drivers/.ec02-mutant.XXXXXXXX)
trap 'rm -rf -- "$mutant"' EXIT
cp -R drivers/nvme/{Cargo.toml,Cargo.lock,src,tests,tools,vectors,build.rs,link.ld} "$mutant/"
sed -i -e 's/if p == phase {/if p == phase || (cqe[3] \& 0xffff) as u16 == cid {/' \
       -e 's/if got_cid != cid || sqid != q as u16 {/if false {/' "$mutant/src/nvme.rs"
echo "== negative control: trust-completion must fail the wrong-id and stale-phase tests"
if cargo test $F --manifest-path "$mutant/Cargo.toml" --target-dir build/ec02-mutant \
    > "$OUT/neg-trust-completion.log" 2>&1; then
    echo "CHECK FAIL: rejection tests pass without the command id and phase checks"; exit 1
fi
for t in completion_with_wrong_command_id_is_rejected completion_with_stale_phase_is_rejected \
         completion_with_wrong_queue_id_is_rejected; do
    grep -q "^test $t ... FAILED" "$OUT/neg-trust-completion.log" \
        || { echo "CHECK FAIL: $t did not fail under trust-completion"; exit 1; }
done
grep -q "^test short_read_is_an_error_not_data ... ok" "$OUT/neg-trust-completion.log" \
    || { echo "CHECK FAIL: unrelated test broke under trust-completion"; exit 1; }
grep -E "^test .* FAILED$" "$OUT/neg-trust-completion.log"
echo "negative control failed as required"
echo "== guest build"
cargo build $F --manifest-path $M --release --target $T --target-dir build/ec02
C=build/ec02/$T/release/tirol-nvme
readelf -h -l -W "$C" > "$OUT/readelf.txt"
if readelf -l -W "$C" | awk '$1=="LOAD" && $(NF-1) ~ /W/ && $(NF-1) ~ /E/' | grep -q .; then
    echo "CHECK FAIL: W+X load segment"; exit 1
fi

if [ $QEMU_RUN = 1 ]; then
    echo "== QEMU cases"
    python3 -I drivers/nvme/check.py "$C" --out "$OUT"
fi
echo "CHECK PASS"
