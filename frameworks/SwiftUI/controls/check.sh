#!/bin/sh
set -eu
cd "$(dirname "$0")"
core=${CORE:-../core}
out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT
ulimit -c 0
swiftc --version
swiftc -swift-version 5 -warnings-as-errors "$core/Graph.swift" "$core/Scene.swift" \
    Controls.swift tests/main.swift -o "$out/replay"

for mode in normal --wrong; do
    status=0
    "$out/replay" "$mode" > "$out/result" || status=$?
    printf '%s\t%s\t' "$mode" "$status" >> "$out/actual"
    cat "$out/result" >> "$out/actual"
done
diff -u tests/expected.tsv "$out/actual"
cat "$out/actual"

if "$out/replay" --duplicate > "$out/trap" 2>&1; then
    echo 'duplicate row accepted' >&2
    exit 1
fi
grep -Fq 'Fatal error: T0 UNSUPPORTED 1 swiftui_duplicate_id' "$out/trap"
echo 'PASS duplicate List row trapped (host diagnostic only)'
