#!/bin/sh
set -eu
cd "$(dirname "$0")"
out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT
ulimit -c 0
swiftc --version
swiftc -swift-version 5 -warnings-as-errors Graph.swift Scene.swift tests/main.swift -o "$out/replay"
"$out/replay" < tests/events.txt > "$out/actual"
diff -u tests/expected.txt "$out/actual"
echo 'PASS host counter, keyed rows, environment, frames and close'

"$out/replay" mutant < tests/events.txt > "$out/mutant"
# The only difference must be an extra body call on each collection change.
sed -E '/^(reverse|remove|insert) /s/^([^ ]+ [^ ]+)/\1,app\/sibling/' tests/expected.txt > "$out/extra"
if cmp -s "$out/actual" "$out/mutant"; then exit 1; fi
diff -u "$out/extra" "$out/mutant"
echo 'PASS detected unrelated sibling on reverse, remove and insert'

echo duplicate > "$out/duplicate"
if "$out/replay" < "$out/duplicate" > "$out/log" 2>&1; then
    echo 'duplicate accepted' >&2
    exit 1
fi
grep -F 'Fatal error: T0 UNSUPPORTED 1 swiftui_duplicate_id' "$out/log"
echo 'PASS duplicate identity trapped (host diagnostic)'
