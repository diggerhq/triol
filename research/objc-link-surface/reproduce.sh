#!/bin/sh
# N01-3 full rerun: rebuild every file in results/ from pinned sources and
# require byte equality with the committed copies, then link.
# Usage: ./reproduce.sh [work dir]   (default ${TMPDIR:-/tmp}/n01-3)
# Needs: network, git, python3, clang 19 (CC), llvm-nm/llvm-ar 19, ld64.lld 19.
# Build products stay in the work dir; nothing there is committed.
#  1. N01's tools at the pinned commit of PR #231 (research/foundation-choice)
#  2. N01 fetch.sh (pinned darling + objc4-951.7) and compile.py, restricted to
#     the darling-foundation stack; N01 recorded 457/517 objects, so do we
#  3. extract.py, surface.py, tbd.py, closure.py, link.py -> results/, then
#     git diff --exit-code results/
set -eu
here=$(cd "$(dirname "$0")" && pwd)
repo=$(cd "$here/../.." && pwd)
work=${1:-${TMPDIR:-/tmp}/n01-3}
N01_REV=afc9315a099e2fa00bd6de44c5afcd51a897a235
[ -d /usr/lib/llvm-19/bin ] && PATH="/usr/lib/llvm-19/bin:$PATH"
CC=${CC:-clang}; export CC
mkdir -p "$work/n01"

git -C "$repo" cat-file -e "$N01_REV^{commit}" 2>/dev/null \
  || git -C "$repo" fetch -q origin "$N01_REV"
git -C "$repo" archive "$N01_REV" research/foundation-choice | tar -x -C "$work/n01"
n01="$work/n01/research/foundation-choice"

# N01's fetch.sh is not rerunnable (git remote add, cp -as); fetch once per dir.
if [ ! -f "$work/src/.n01-3-fetched" ]; then
  sh "$n01/tools/fetch.sh" "$work/src"
  touch "$work/src/.n01-3-fetched"
fi
( cd "$n01" && N01_ONLY='^(darling-foundation|darling-corefoundation|darling-cfnetwork|darling-cocotron/CoreAutoLayout)/' \
    python3 -I tools/compile.py candidates.json "$work/src" "$work/src/darling" "$work/work" "$work/build.json" "${JOBS:-8}" )

cd "$here"
python3 -I tools/extract.py "$work/build.json" "$work/work" results/symbols.tsv results/failures.tsv
python3 -I tools/surface.py "$work/src/objc4" "$work/src/darling" results/objc-surface.tsv
python3 -I tools/tbd.py results/objc-surface.tsv results/symbols.tsv results/libobjc.tbd
python3 -I tools/closure.py results ../v2-demand/matrix.tsv

res=$($CC -print-resource-dir)
d="$work/src/darling"
$CC -target arm64-apple-macosx11 -nostdinc -isystem "$res/include" -isystem "$d/src/include" \
  -isystem "$d/Developer/Platforms/MacOSX.platform/Developer/SDKs/MacOSX.sdk/usr/include" \
  -I "$work/work/objc4-include" -fno-objc-arc -c tests/consumer.m -o "$work/consumer.o"
python3 -I tools/link.py "$work/build.json" "$work/work/obj/darling-foundation" "$work/consumer.o" \
  results "$work/link" ../v2-demand/matrix.tsv

git -C "$repo" diff --exit-code --stat -- research/objc-link-surface/results \
  || { echo "reproduce.sh: DRIFT, results differ from the committed copies" >&2; exit 1; }
./check.sh
echo "reproduce.sh: results match; Foundation consumer links; negatives fail as required"
