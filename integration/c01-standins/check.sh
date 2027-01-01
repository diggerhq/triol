#!/bin/sh
set -eu
cd "$(dirname "$0")"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
python3 -I lint.py --baseline
mkdir -p "$work/tree/runtime" "$work/tree/qa/c01-chain" "$work/tree/integration/c01-standins"
cp ../../runtime/file-io/caller.c "$work/tree/runtime/caller.c"
name=@rpath/libtirol_c01_standin.dylib
for dir in qa/c01-chain integration/c01-standins; do
    printf '%s\n' "$name" > "$work/tree/$dir/fixture"
done
python3 -I lint.py "$work/tree"
printf '%s\n' "$name" >> "$work/tree/runtime/caller.c"
if python3 -I lint.py "$work/tree" > "$work/leak"; then
    echo "accepted leaked install name" >&2
    exit 1
fi
grep '^runtime/caller.c:.*forbidden stand-in install name' "$work/leak"
echo 'PASS planted runtime reference rejected'
python3 -IB guest.py "$work"
