#!/bin/sh
# U17 host check: format, build, replay, negative control, independent PDF
# readers when present (apt: qpdf poppler-utils). Rust only, no Cargo deps.
set -eu
cd "$(dirname "$0")"
out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT
rc="rustc --edition 2021 -Dwarnings"
build() { # build <dir> <lib.rs>
    mkdir -p "$1"
    $rc --crate-name u17 --crate-type lib "$2" -o "$1/libu17.rlib"
    $rc --test tests/replay.rs --extern u17="$1/libu17.rlib" -o "$1/replay"
}
rustfmt --edition 2021 --check src/lib.rs src/profile.rs tests/replay.rs bin/grade.rs
build "$out/ok" src/lib.rs
$rc bin/grade.rs --extern u17="$out/ok/libu17.rlib" -o "$out/grade"
mkdir -p "$out/art"
U17_OUT="$out/art" "$out/ok/replay" --test-threads=1
"$out/grade" "$out/art/receipt.pdf" tests/receipt.profile

# Negative control: drop the one guard that keeps unavailable services from
# reporting success. The delegate's independent check must catch it.
grep -c 'U17-GUARD' src/lib.rs | grep -qx 1
mkdir -p "$out/bad/src"
sed '/U17-GUARD/d' src/lib.rs >"$out/bad/src/lib.rs"
cp src/profile.rs "$out/bad/src/"
build "$out/bad" "$out/bad/src/lib.rs" 2>/dev/null || { echo "FAIL unguarded build"; exit 1; }
if "$out/bad/replay" --test-threads=1 unsupported_service >"$out/bad/log" 2>&1; then
    echo "FAIL negative control: unguarded build passed"; exit 1
fi
grep -q 'T0 PANIC share_false_success com.apple.share.Mail.compose' "$out/bad/log" || { cat "$out/bad/log"; exit 1; }

# Independent readers (not ours) when installed; CI installs both.
if command -v qpdf >/dev/null && command -v pdftotext >/dev/null; then
    for f in receipt note; do qpdf --check "$out/art/$f.pdf" >/dev/null; done
    pdftotext -layout -f 1 -l 1 "$out/art/receipt.pdf" "$out/p1.txt"
    pdftotext -layout -f 2 -l 2 "$out/art/receipt.pdf" "$out/p2.txt"
    grep -q 'Tirol Receipt (U17)' "$out/p1.txt"
    grep -Eq 'Item 25 +widget +€25\.50' "$out/p1.txt"
    ! grep -q 'Item 26' "$out/p1.txt"
    grep -Eq 'Item 26 +widget' "$out/p2.txt"
    grep -Eq 'Item 50 +widget +€50\.50' "$out/p2.txt"
    [ "$(pdfinfo "$out/art/receipt.pdf" | sed -n 's/^Pages: *//p')" = 2 ]
    pdfinfo "$out/art/receipt.pdf" | grep -q 'Page size: *612 x 792 pts (letter)'
    echo "PASS qpdf --check and poppler text/page checks"
else
    echo "SKIP independent readers (qpdf, poppler-utils) not installed"
fi
echo "PASS host replay; unguarded build caught as share_false_success"
