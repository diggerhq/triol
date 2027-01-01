#!/bin/sh
set -eu
export PATH=/usr/lib/llvm-19/bin:$PATH
here=$(cd "$(dirname "$0")" && pwd)
python3 -I "$here/test.py"
if [ -n "${RESULTS:-}" ]; then
    python3 -I "$here/verify.py" "$RESULTS" "$here"
fi
