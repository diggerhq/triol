#!/bin/sh
# I03 offline check (CI row): sweep verifier controls. No network, no compiler.
# With a sweep output directory, also verify the committed table against it:
#   sh check.sh /tmp/i03/out
set -eu
here=$(cd "$(dirname "$0")" && pwd)
python3 -IB "$here/sweep_table.py" selftest
python3 -IB "$here/pbx.py" selftest
if [ $# -gt 0 ]; then
    python3 -IB "$here/sweep_table.py" verify "$1" "$here/sweep-table.json"
fi
