#!/bin/sh
# Run as a consumer of the pinned Y02 test harness, in a disposable tree.
set -eu
cd "$(dirname "$0")"
repo=$(git rev-parse --show-toplevel)
out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT
rev=f9447bc996d2bd1758860fed39610f33f130ce1c
git -C "$repo" archive "$rev" system/prefs > "$out/prefs.tar"
tar xf "$out/prefs.tar" -C "$out"
ln -s "$repo/kernel" "$out/kernel"
ln -s "$repo/runtime" "$out/runtime"
export FIXTURE="$out/Demo.app"
python3 -I tests/fixture.py "$FIXTURE" binary
dest="$out/system/prefs/tests"
cp tests/daemon.rs "$dest/n04.rs"
mkdir "$dest/files"
cp src/*.rs "$dest/files/"
mv "$dest/files/lib.rs" "$dest/files/mod.rs"
printf '\n[features]\ny02 = []\n' >> "$out/system/prefs/Cargo.toml"
cd "$out/system/prefs"
cargo test --offline --locked --features y02 --test n04
