#!/bin/sh
# N01-2-3 test command.
#   ./check.sh          offline: unit tests (stub traps, metric-returning mutants,
#                       tampered results), stub check, verify committed counts.
#                       Needs python3 and a host C compiler (cc, or HOST_CC) and nm.
#   ./check.sh --full   also fetch N01-2 at its pin and its upstream inputs, and
#                       compile: positive, negative, recount cross-check, arm64 stub.
#                       Needs git, clang 21 (CC), llvm-nm (NM); CLANG_RESOURCE_DIR
#                       when the builtin headers live apart (Nix). N01_2_3_DIR reuses a fetch.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
cd "$here"
python3 -I -m unittest discover -s tests -v
python3 -I tools/stubcheck.py
python3 -I tools/check.py verify
[ "${1:-}" = "--full" ] || exit 0
dir=${N01_2_3_DIR:-$(mktemp -d)}
sh tools/fetch.sh "$dir"
python3 -I tools/check.py full "$dir"
