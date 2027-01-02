#!/bin/sh
# N01-2 test command.
#   ./check.sh           offline: unit tests (tamper negatives) + verify the committed counts
#   ./check.sh --full    also fetch the pinned inputs and compile: positive (4 core files,
#                        llvm-nm NSApplication), negative (shim without __NSInitializeProcess),
#                        and a full rebuild that must equal results/build-files.tsv.
# --full needs git, clang 21 (CC), llvm-nm (NM); CLANG_RESOURCE_DIR if the clang
# install keeps its builtin headers elsewhere (e.g. Nix). N01_2_SRC reuses a fetch.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
cd "$here"
python3 -I -m unittest discover -s tests -v
python3 -IB link/test_appkit.py
python3 -IB link/test_view_pixels.py
python3 -IB link/test_coredata.py
python3 -IB link/test_hitoolbox.py
python3 -IB link/test_apple_events.py
python3 -IB link/test_regions.py
(
    tmp=$(mktemp -d)
    trap 'rm -rf "$tmp"' EXIT
    cc -std=c11 -Wall -Werror link/surface_test.c -o "$tmp/surface"
    "$tmp/surface"
)
python3 -IB -c 'import sys; sys.path.insert(0, "."); from link.local_ref import test; test()'
python3 -I tools/check.py verify
[ "${1:-}" = "--full" ] || exit 0
src=${N01_2_SRC:-$(mktemp -d)/src}
sh tools/fetch.sh "$src"
work=$(mktemp -d)
python3 -I tools/check.py positive "$src" "$work/pos"
python3 -I tools/check.py negative "$src" "$work/neg"
python3 -I tools/check.py rebuild "$src" "$work/all"
