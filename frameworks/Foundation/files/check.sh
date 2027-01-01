#!/bin/sh
set -eu
cd "$(dirname "$0")"
out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT
export FIXTURE="$out/Demo.app"
python3 -I tests/fixture.py "$FIXTURE"
build() {
    rustc --edition=2021 -Dwarnings --crate-type lib --crate-name files "$1/lib.rs" -o "$out/libfiles.rlib"
    rustc --edition=2021 -Dwarnings --test tests/host.rs --extern files="$out/libfiles.rlib" -o "$out/host"
}
build src
"$out/host"
cp -R src "$out/"
sed -i 's/.copied()/.rev().copied()/' "$out/src/lib.rs"
build "$out/src"
# Restore the fixture after the global-resource precedence test.
export FIXTURE="$out/Mutant.app"
python3 -I tests/fixture.py "$FIXTURE"
if "$out/host" --exact bundles >"$out/negative" 2>&1; then
    echo "reversed order escaped" >&2
    exit 1
fi
grep -F 'language order ["fr", "en"]' "$out/negative"
echo "reversed-order mutant rejected"
