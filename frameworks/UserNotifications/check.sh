#!/bin/sh
# U20 UserNotifications host checks. Run from anywhere; needs rustc 1.90+ and python3.
set -eu
cd "$(dirname "$0")"
out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT
rustfmt --edition 2021 --check src/lib.rs tests/center.rs tests/stubs/mod.rs
rustc --edition 2021 -Dwarnings --crate-name u20 --crate-type lib src/lib.rs -o "$out/libu20.rlib"
rustc --edition 2021 -Dwarnings --test tests/center.rs --extern u20="$out/libu20.rlib" -L "$out" -o "$out/center"
U20_OUT="$out" "$out/center" --test-threads=1
python3 check.py wire vectors/wire.txt
python3 check.py grade "$out/positive.t0"
# Negative control: the transcript with an unsupported call must fail the grader.
if python3 check.py grade "$out/unsupported.t0" > "$out/neg.txt"; then
  echo "negative control was not caught"; exit 1
fi
cat "$out/neg.txt"
grep -q '^FAIL unsupported launch=2 symbol=un_setbadgecount_withcompletionh$' "$out/neg.txt"
echo "U20 check: PASS"
