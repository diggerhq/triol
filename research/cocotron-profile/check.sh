#!/bin/sh
# N01-2-1 test command.
#   ./check.sh          offline: unit tests (tamper negatives) + verify header, declarations and report
#                       + clang -fsyntax-only probe per declaration, with and without its line (needs clang)
#   ./check.sh --full   also build against N01-2 (pinned commit, read-only): baseline, positive,
#                       one negative per declaration, full AppKit rebuild; the report must be
#                       byte-equal to results/report.json.
# --full needs git, clang 21 (CC), llvm-nm (NM), network for N01-2's fetch.sh; CLANG_RESOURCE_DIR
# when the builtin headers live apart from the compiler. N01_2_SRC reuses a fetched tree,
# N01_2_DIR an extracted research/cocotron-appkit.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
cd "$here"
python3 -I -m unittest discover -s tests -v
python3 -I tools/check.py verify
python3 -I tools/check.py probe
[ "${1:-}" = "--full" ] || exit 0
commit=$(python3 -I -c 'import json; print(json.load(open("declarations.json"))["n01_2"]["commit"])')
tmp=$(mktemp -d)
n012=${N01_2_DIR:-}
if [ -z "$n012" ]; then
  git cat-file -e "$commit^{commit}" 2>/dev/null || git fetch -q origin worker/N01-2 "$commit" 2>/dev/null || git fetch -q origin "$commit"
  git -C "$(git rev-parse --show-toplevel)" archive "$commit" research/cocotron-appkit | tar -x -C "$tmp"
  n012=$tmp/research/cocotron-appkit
fi
src=${N01_2_SRC:-$tmp/src}
sh "$n012/tools/fetch.sh" "$src"
python3 -I tools/check.py full "$src" "$n012" "$tmp/work" --all
