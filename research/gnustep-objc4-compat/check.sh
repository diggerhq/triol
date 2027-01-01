#!/bin/sh
# Offline checks (CI): gaps, patches (LGPL header, strict hunks, cast table),
# prefix-header markers, committed results, and unit tests with negative cases.
# Needs python3 only.
#   check.sh --full   also fetch the pinned inputs and run the compile controls,
#                     the cast audit and the compile tests (reproduce.sh; needs
#                     git, clang and network; GSC_SCRATCH reuses a scratch dir)
set -eu
cd "$(dirname "$0")"
if [ "${1:-}" = "--full" ]; then exec ./reproduce.sh; fi
python3 -I tools/layer.py offline
python3 -I tests/test_layer.py -v
