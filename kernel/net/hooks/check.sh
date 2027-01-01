#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/../../.."
root=$PWD
pin=e50de82e9cf6686f50fc51f43e26e6e0ca2ae394
git cat-file -e "$pin^{commit}" 2>/dev/null || git fetch --depth=1 origin "$pin"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
git archive "$pin:kernel/net-tcp" Cargo.toml Cargo.lock src tests vector.json | tar -xC "$tmp"
net=$tmp/build/kernel/net
mkdir -p "$net/build/f10"
cp -R kernel/net/{Cargo.toml,Cargo.lock,src,tests,hooks} "$net/"
ln -s "$root/drivers/network" "$net/build/f10/network"
ln -s "$root/kernel/vfs" "$tmp/build/kernel/vfs"
cd "$tmp"
export RUST_MIN_STACK=8388608 CARGO_TARGET_DIR=$tmp/target
rustc -V
sha256sum tests/link.rs vector.json
cargo build --release --locked --offline --manifest-path "$net/Cargo.toml" --lib
nm -C target/release/libtirol_net.rlib > symbols
grep -q 'tirol_net::' symbols
if grep -E 'inject_tcp|swap_tcp' symbols; then exit 1; fi
echo 'release: no TCP fault hook symbols'
cat >> "$net/Cargo.toml" <<'TOML'

[[test]]
name = "faults"
path = "hooks/host.rs"
TOML
host() {
    cargo test --manifest-path "$net/Cargo.toml" --locked --offline --test faults
}
host
cargo test --release --locked --offline --test link lossy_stream -- --exact --nocapture | tee baseline.log
git apply --no-index "$net/hooks/link.patch"
cargo test --release --locked --offline --test link lossy_stream -- --exact --nocapture | tee run.log
for log in baseline.log run.log; do
    grep -Fq '15209/304567 dropped, 61899 swaps, both CLOSED' "$log"
done
sed -i 's/Action::Drop => false/Action::Drop => true/' "$net/hooks/tcp.rs"
if host > mutant.log 2>&1; then echo 'ignored drop survived'; exit 1; fi
grep 'drop ignored' mutant.log
