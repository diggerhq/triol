#!/bin/sh
set -eu
cd "$(dirname "$0")/.."
out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT
export CARGO_TARGET_DIR="$out/target"
target=aarch64-unknown-none-softfloat
for assertions in false true; do
    if CARGO_PROFILE_RELEASE_DEBUG_ASSERTIONS=$assertions cargo build --locked --offline \
        --target "$target" --release --features test-seed >"$out/release" 2>&1; then
        echo "test-seed leaked into release"; exit 1
    fi
    grep -F 'test-seed requires a debug profile' "$out/release" || { cat "$out/release"; exit 1; }
done
cargo build --locked --offline --target "$target" --release

root=$(cd ../.. && pwd)
export ARC4="$root/runtime/arc4random"
test -f "$ARC4/guest.py" || { echo 'Need runtime/arc4random from #344 (see README)'; exit 1; }
sh "$root/integration/dynamic/fixtures/build.sh" "$out/images"
sh "$root/runtime/libsystem/build-protected.sh" "$out/objects"
# Stage the unmodified K10-1 driver with only its kernel builder redirected.
stage="$out/runtime/arc4random"
mkdir -p "$stage/stubs"
ln -s "$root/integration" "$root/fixtures" "$root/rust-toolchain.toml" "$out/"
ln -s "$root/runtime/start" "$out/runtime/"
ln -s "$ARC4"/*.c "$ARC4"/*.py "$stage/"
ln -s "$ARC4/stubs/getentropy.S" "$PWD/test-seed/c06_entropy.py" "$stage/stubs/"
driver="$PWD/test-seed/verify.py"
cd "$stage"
python3 -I ref.py
python3 -I "$driver" "$out"
